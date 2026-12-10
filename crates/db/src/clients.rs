//! What each client is given: the statement, a read-only connection for a
//! reading run, the password by environment, and the arguments that keep
//! the person's rc files and the client's own commands out.

use std::ffi::OsString;
use std::path::Path;

use ovra_services::protocol::db::{DbColumn, DbKind, DbRows, DbSchema, DbTable};
use ovra_services::protocol::{ErrorCode, ProtocolError};
use ovra_services::{FoundDb, Result};
use url::Url;

use crate::csv;
use crate::run::{DUMP_LIMIT, LIMIT, Output, Run, internal};

/// How to reach a server database: the URL without its password, and the
/// password apart, as given and as written in the URL.
struct Server {
    url: Url,
    password: String,
    written: String,
}

impl Server {
    /// What must never show in an error.
    fn secrets(&self) -> Vec<String> {
        vec![self.password.clone(), self.written.clone()]
    }
}

/// The only query parameters a client sees: none can send the connection
/// elsewhere (`hostaddr`, `service`) or change its session (`options`).
/// A `host` parameter is kept: where the database is local, `find` made
/// sure each of its hosts is a socket or this computer.
const KEPT_PARAMS: [&str; 5] = [
    "sslmode",
    "application_name",
    "connect_timeout",
    "host",
    "port",
];

/// Postgres settings for every agent run: quotes read the way the core's
/// checker reads them.
const PG_OPTIONS: &str = "-c standard_conforming_strings=on";

/// A role that may read the computer's files (a superuser, the usual role
/// of a local database) reads as `pg_read_all_data` instead, which may not.
const PG_DEMOTE: &str = "DO $ovra$ BEGIN \
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = current_user AND rolsuper) \
       OR EXISTS (SELECT 1 FROM pg_roles r WHERE r.rolname IN \
         ('pg_read_server_files', 'pg_write_server_files', 'pg_execute_server_program') \
         AND pg_has_role(current_user, r.oid, 'MEMBER')) THEN \
      IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'pg_read_all_data') THEN \
        RAISE EXCEPTION 'this role may read the computer''s files and Postgres before 14 has no role to read as: ask the person to run it'; \
      END IF; \
      SET LOCAL ROLE pg_read_all_data; \
    END IF; \
  END $ovra$";

/// MySQL settings for every agent run: quotes read the way the core's
/// checker reads them.
const MY_MODE: &str = "SET SESSION sql_mode = REPLACE(REPLACE(@@sql_mode, 'NO_BACKSLASH_ESCAPES', ''), 'ANSI_QUOTES', '')";

fn server(db: &FoundDb) -> Result<Server> {
    let mut url = Url::parse(&db.conn).map_err(|_| internal("the database URL is not readable"))?;
    let written = url.password().unwrap_or_default().to_owned();
    let password = url
        .password()
        // As libpq reads it: `%xx` decoded, `+` kept.
        .map(|p| {
            percent_encoding::percent_decode_str(p)
                .decode_utf8_lossy()
                .into_owned()
        })
        .unwrap_or_default();
    let _ = url.set_password(None);
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| KEPT_PARAMS.contains(&k.as_ref()))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    url.set_query(None);
    if !kept.is_empty() {
        url.query_pairs_mut().extend_pairs(kept);
    }
    Ok(Server {
        url,
        password,
        written,
    })
}

fn os(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

/// `psql` for a statement: no `.psqlrc`, stop at the first error, CSV out.
/// With `plain`, a read keeps its user: only for Ovra's own questions.
fn psql(server: &Server, sql: &str, write: bool, plain: bool) -> Run<'static> {
    let url = server.url.to_string();
    let mut args = os(&["-X", "-v", "ON_ERROR_STOP=1", "--csv", "-P", "null=\\N"]);
    if write {
        args.extend(os(&["-c", sql]));
    } else {
        // Read-only twice: the session's default and the transaction it
        // runs in, which a single reading statement cannot leave.
        let demote = if plain {
            "SET LOCAL application_name = 'ovra'"
        } else {
            PG_DEMOTE
        };
        args.extend(os(&[
            "-q",
            "-c",
            "BEGIN TRANSACTION READ ONLY",
            "-c",
            demote,
            "-c",
            sql,
            "-c",
            "ROLLBACK",
        ]));
    }
    args.extend(os(&["-d", &url]));
    let options = if write {
        PG_OPTIONS.to_owned()
    } else {
        format!("{PG_OPTIONS} -c default_transaction_read_only=on")
    };
    let env = vec![
        ("PGPASSWORD", server.password.clone()),
        ("PGOPTIONS", options),
    ];
    Run {
        program: "psql",
        args,
        env,
        stdin: None,
        secrets: server.secrets(),
        limit: LIMIT,
    }
}

/// The connection arguments of `mysql` and `mysqldump`: no option files.
fn mysql_args(server: &Server) -> Vec<OsString> {
    let url = &server.url;
    let host = match url.host_str().unwrap_or("") {
        "" | "localhost" => "127.0.0.1",
        host => host,
    };
    let port = url.port().unwrap_or(3306).to_string();
    let mut args = os(&["--no-defaults", "--protocol=TCP", "-h", host, "-P", &port]);
    if !url.username().is_empty() {
        args.extend(os(&["-u", url.username()]));
    }
    args
}

/// The database a MySQL URL names. A name that starts with `-` would
/// read as an option to `mysqldump`, so it is not used.
fn mysql_db(server: &Server) -> Result<String> {
    let name = server.url.path().trim_start_matches('/');
    if name.starts_with('-') || name.contains('/') || name.contains('%') {
        return Err(internal("this MySQL database name cannot be used"));
    }
    Ok(name.to_owned())
}

fn mysql(server: &Server, sql: &str, write: bool) -> Result<Run<'static>> {
    let mut args = mysql_args(server);
    args.extend(os(&["--batch", "--local-infile=0"]));
    let init = if write {
        MY_MODE.to_owned()
    } else {
        format!("{MY_MODE}, SESSION transaction_read_only = ON")
    };
    args.push(format!("--init-command={init}").into());
    let db = mysql_db(server)?;
    if !db.is_empty() {
        args.extend(os(&["-D", &db]));
    }
    args.extend(os(&["-e", sql]));
    Ok(Run {
        program: "mysql",
        args,
        env: vec![("MYSQL_PWD", server.password.clone())],
        stdin: None,
        secrets: server.secrets(),
        limit: LIMIT,
    })
}

fn command(db: &FoundDb, sql: &str, write: bool) -> Result<Run<'static>> {
    Ok(match db.info.kind {
        DbKind::Postgres => psql(&server(db)?, sql, write, false),
        DbKind::Mysql => mysql(&server(db)?, sql, write)?,
        DbKind::Sqlite => return Err(internal("SQLite runs in Ovra itself")),
    })
}

pub(crate) async fn run(db: &FoundDb, sql: &str, limit: usize, write: bool) -> Result<DbRows> {
    if db.info.kind == DbKind::Sqlite {
        return crate::lite::run(db, sql, limit, write).await;
    }
    let output = command(db, sql, write)?.go().await?;
    Ok(rows(db.info.kind, &output, limit, write))
}

/// The client's output as rows, at most `limit`.
fn rows(kind: DbKind, output: &Output, limit: usize, write: bool) -> DbRows {
    let mut text = output.stdout.as_str();
    let mut changed = None;
    if kind == DbKind::Postgres && write {
        // A change's command tag ends the output: `UPDATE 3`, `INSERT 0 1`.
        let trimmed = text.trim_end();
        let (rest, last) = trimmed.rsplit_once('\n').unwrap_or(("", trimmed));
        let tag = last.starts_with(|c: char| c.is_ascii_uppercase())
            && last
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == ' ');
        if tag {
            let word = last.split(' ').next().unwrap_or("");
            if matches!(word, "INSERT" | "UPDATE" | "DELETE" | "MERGE") {
                changed = last.rsplit(' ').next().and_then(|n| n.parse().ok());
            }
            text = rest;
        }
    }
    let mut all = match kind {
        DbKind::Mysql => tsv(text),
        _ => csv::parse(text),
    };
    let columns = if all.is_empty() {
        Vec::new()
    } else {
        all.remove(0)
            .into_iter()
            .map(Option::unwrap_or_default)
            .collect()
    };
    let truncated = output.cut || all.len() > limit;
    all.truncate(limit);
    DbRows {
        columns,
        rows: all,
        truncated,
        changed,
    }
}

/// `mysql --batch` output: tabs between fields, `\t`, `\n`, `\\` escaped,
/// `NULL` for NULL.
fn tsv(text: &str) -> Vec<Vec<Option<String>>> {
    text.lines()
        .map(|line| {
            line.split('\t')
                .map(|field| {
                    (field != "NULL").then(|| {
                        let mut out = String::new();
                        let mut chars = field.chars();
                        while let Some(c) = chars.next() {
                            if c != '\\' {
                                out.push(c);
                                continue;
                            }
                            match chars.next() {
                                Some('t') => out.push('\t'),
                                Some('n') => out.push('\n'),
                                Some('0') => out.push('\0'),
                                Some(other) => out.push(other),
                                None => out.push('\\'),
                            }
                        }
                        out
                    })
                })
                .collect()
        })
        .collect()
}

/// `table` as a quoted literal; the core let through only letters, digits,
/// `_`, `$` and `.`.
fn literal(table: &str) -> Result<String> {
    if table
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "_$.".contains(c))
    {
        Ok(format!("'{table}'"))
    } else {
        Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "not a table name",
        ))
    }
}

pub(crate) async fn schema(db: &FoundDb, table: Option<&str>) -> Result<DbSchema> {
    let (columns, notes) = match db.info.kind {
        DbKind::Postgres => {
            let only =
                match table.map(|t| t.rsplit_once('.').map_or((None, t), |(s, t)| (Some(s), t))) {
                    Some((schema, name)) => {
                        let mut filter = format!(" and c.table_name = {}", literal(name)?);
                        if let Some(schema) = schema {
                            filter.push_str(&format!(" and c.table_schema = {}", literal(schema)?));
                        }
                        filter
                    }
                    None => String::new(),
                };
            let columns = format!(
                "select case when c.table_schema = 'public' then c.table_name else c.table_schema || '.' || c.table_name end, \
                 c.column_name, c.data_type, c.is_nullable, \
                 exists (select 1 from pg_index i join pg_attribute a \
                   on a.attrelid = i.indrelid and a.attnum = any(i.indkey) \
                   where i.indisprimary and a.attname = c.column_name \
                   and i.indrelid = (quote_ident(c.table_schema) || '.' || quote_ident(c.table_name))::regclass) \
                 from information_schema.columns c \
                 where c.table_schema not in ('pg_catalog', 'information_schema'){only} \
                 order by c.table_schema, c.table_name, c.ordinal_position"
            );
            let notes = table
                .map(|t| {
                    let name = t.rsplit('.').next().unwrap_or(t);
                    literal(name).map(|name| {
                        format!(
                            "select indexdef from pg_indexes where tablename = {name} \
                             union all select conname || ' ' || pg_get_constraintdef(oid) from pg_constraint \
                             where contype = 'f' and conrelid::regclass::text in ({name}, {})",
                            literal(t).unwrap_or_default()
                        )
                    })
                })
                .transpose()?;
            (columns, notes)
        }
        DbKind::Mysql => {
            let only = table
                .map(|t| literal(t).map(|t| format!(" and table_name = {t}")))
                .transpose()?
                .unwrap_or_default();
            let columns = format!(
                "select table_name, column_name, column_type, is_nullable, column_key = 'PRI' \
                 from information_schema.columns where table_schema = database(){only} \
                 order by table_name, ordinal_position"
            );
            let notes = table
                .map(|t| {
                    literal(t).map(|t| {
                        format!(
                            "select concat(index_name, ' (', group_concat(column_name order by seq_in_index), ')') \
                             from information_schema.statistics where table_schema = database() and table_name = {t} \
                             group by index_name"
                        )
                    })
                })
                .transpose()?;
            (columns, notes)
        }
        DbKind::Sqlite => {
            let only = table
                .map(|t| literal(t).map(|t| format!(" and m.name = {t}")))
                .transpose()?
                .unwrap_or_default();
            let columns = format!(
                "select m.name, p.name, p.type, case when p.\"notnull\" then 'NO' else 'YES' end, p.pk > 0 \
                 from sqlite_master m join pragma_table_info(m.name) p \
                 where m.type = 'table' and m.name not like 'sqlite_%'{only} order by m.name, p.cid"
            );
            let notes = table
                .map(|t| {
                    literal(t).map(|t| {
                        format!(
                            "select sql from sqlite_master where type = 'index' and tbl_name = {t} and sql is not null"
                        )
                    })
                })
                .transpose()?;
            (columns, notes)
        }
    };
    let rows = run(db, &columns, usize::MAX, false).await?;
    let mut tables: Vec<DbTable> = Vec::new();
    for row in rows.rows {
        let field = |i: usize| row.get(i).cloned().flatten().unwrap_or_default();
        let name = field(0);
        let column = DbColumn {
            name: field(1),
            ty: field(2),
            nullable: field(3).eq_ignore_ascii_case("YES"),
            key: matches!(field(4).as_str(), "t" | "1" | "true"),
        };
        match tables.last_mut() {
            Some(last) if last.name == name => last.columns.push(column),
            _ => tables.push(DbTable {
                name,
                columns: vec![column],
                notes: Vec::new(),
            }),
        }
    }
    if let (Some(notes), Some(first)) = (notes, tables.first_mut()) {
        let found = run(db, &notes, 200, false).await?;
        first.notes = found
            .rows
            .into_iter()
            .filter_map(|r| r.into_iter().next().flatten())
            .collect();
    }
    Ok(DbSchema { tables })
}

/// Postgres: a superuser, or a member of a server-file role; MySQL: FILE
/// or SUPER. Asked of the connection's own user, before any demotion.
pub(crate) async fn privileged(db: &FoundDb) -> Result<bool> {
    let sql = match db.info.kind {
        DbKind::Sqlite => return Ok(false),
        DbKind::Postgres => {
            "SELECT EXISTS (SELECT 1 FROM pg_roles r WHERE (r.rolsuper OR r.rolname IN \
               ('pg_read_server_files', 'pg_write_server_files', 'pg_execute_server_program')) \
               AND pg_has_role(session_user, r.oid, 'MEMBER'))"
        }
        DbKind::Mysql => {
            "SELECT (SELECT COUNT(*) FROM information_schema.user_privileges WHERE privilege_type IN ('FILE', 'SUPER') \
               AND grantee = CONCAT(CHAR(39), LEFT(CURRENT_USER(), LENGTH(CURRENT_USER()) - LENGTH(SUBSTRING_INDEX(CURRENT_USER(), '@', -1)) - 1), \
                 CHAR(39), '@', CHAR(39), SUBSTRING_INDEX(CURRENT_USER(), '@', -1), CHAR(39))) \
             + (COALESCE(CURRENT_ROLE(), 'NONE') <> 'NONE')"
        }
    };
    let run = match db.info.kind {
        DbKind::Postgres => psql(&server(db)?, sql, false, true),
        _ => command(db, sql, false)?,
    };
    let output = run.go().await?;
    let found = rows(db.info.kind, &output, 1, false);
    let answer = found
        .rows
        .first()
        .and_then(|r| r.first().cloned().flatten());
    Ok(!matches!(answer.as_deref(), Some("f" | "0" | "false")))
}

/// Names with control characters could turn a MySQL dump into client
/// commands when it is read back: such a database is not snapshotted.
const MY_NAMES: &str = "SELECT (SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = DATABASE() AND table_name REGEXP '[[:cntrl:]\\\\\\\\]') \
    + (SELECT COUNT(*) FROM information_schema.columns WHERE table_schema = DATABASE() AND column_name REGEXP '[[:cntrl:]\\\\\\\\]') \
    + (SELECT COUNT(*) FROM information_schema.routines WHERE routine_schema = DATABASE() AND routine_name REGEXP '[[:cntrl:]\\\\\\\\]') \
    + (SELECT COUNT(*) FROM information_schema.triggers WHERE trigger_schema = DATABASE() AND trigger_name REGEXP '[[:cntrl:]\\\\\\\\]') \
    + (SELECT COUNT(*) FROM information_schema.events WHERE event_schema = DATABASE() AND event_name REGEXP '[[:cntrl:]\\\\\\\\]') \
    + (SELECT COUNT(*) FROM information_schema.statistics WHERE table_schema = DATABASE() AND index_name REGEXP '[[:cntrl:]\\\\\\\\]') \
    + (SELECT COUNT(*) FROM information_schema.table_constraints WHERE constraint_schema = DATABASE() AND constraint_name REGEXP '[[:cntrl:]\\\\\\\\]')";

pub(crate) async fn snapshot(db: &FoundDb, to: &Path) -> Result<u64> {
    if db.info.kind == DbKind::Mysql {
        let found = run(db, MY_NAMES, 1, false).await?;
        let count = found
            .rows
            .first()
            .and_then(|r| r.first().cloned().flatten());
        if count.as_deref() != Some("0") {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "a table, column or routine name holds a control character or a backslash: rename it before a snapshot",
            ));
        }
    }
    if let Some(dir) = to.parent() {
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|e| internal(format!("could not make the snapshot folder: {e}")))?;
    }
    if db.info.kind == DbKind::Sqlite {
        return crate::lite::snapshot(db, to).await;
    }
    let run = match db.info.kind {
        DbKind::Postgres => {
            let server = server(db)?;
            let mut args = os(&["-Fc", "--no-owner", "-f"]);
            args.push(to.into());
            args.extend(os(&["-d", server.url.as_str()]));
            Run {
                program: "pg_dump",
                args,
                env: vec![("PGPASSWORD", server.password.clone())],
                stdin: None,
                secrets: server.secrets(),
                limit: DUMP_LIMIT,
            }
        }
        DbKind::Mysql => {
            let server = server(db)?;
            let mut args = mysql_args(&server);
            args.extend(os(&["--single-transaction", "--routines"]));
            let mut file = OsString::from("--result-file=");
            file.push(to);
            args.push(file);
            let name = mysql_db(&server)?;
            if name.is_empty() {
                return Err(internal(
                    "a MySQL snapshot needs the database's name in its URL",
                ));
            }
            args.push("--".into());
            args.push(name.into());
            Run {
                program: "mysqldump",
                args,
                env: vec![("MYSQL_PWD", server.password.clone())],
                stdin: None,
                secrets: server.secrets(),
                limit: DUMP_LIMIT,
            }
        }
        DbKind::Sqlite => return Err(internal("SQLite runs in Ovra itself")),
    };
    run.go().await?;
    if db.info.kind == DbKind::Mysql {
        dump_is_sql(to).await?;
    }
    let meta = tokio::fs::metadata(to)
        .await
        .map_err(|e| internal(format!("the snapshot was not written: {e}")))?;
    Ok(meta.len())
}

/// A MySQL dump is read back by the `mysql` client: a line it would take
/// as its own command makes the snapshot unusable, and it is deleted.
async fn dump_is_sql(file: &Path) -> Result<()> {
    let text = tokio::fs::read(file)
        .await
        .map_err(|e| internal(format!("the snapshot was not written: {e}")))?;
    let text = String::from_utf8_lossy(&text);
    let client = text.lines().any(|line| {
        let line = line.trim_start();
        let word = line
            .split(|c: char| c.is_whitespace() || c == ';')
            .next()
            .unwrap_or("");
        let word = word.to_ascii_uppercase();
        let delimiter =
            word == "DELIMITER" && matches!(line.trim_end(), "DELIMITER ;;" | "DELIMITER ;");
        line.starts_with('\\') || (!delimiter && CLIENT_WORDS.contains(&word.as_str()))
    });
    if client {
        let _ = tokio::fs::remove_file(file).await;
        return Err(ProtocolError::new(
            ErrorCode::Conflict,
            "the dump holds a line the mysql client would run as its own command: no snapshot",
        ));
    }
    Ok(())
}

/// Words `mysql` reads as its own commands at the start of a line.
const CLIENT_WORDS: [&str; 12] = [
    "SYSTEM",
    "CONNECT",
    "TEE",
    "PAGER",
    "EDIT",
    "SOURCE",
    "DELIMITER",
    "USE",
    "CHARSET",
    "PROMPT",
    "NOTEE",
    "NOPAGER",
];

/// A snapshot file is what its database's kind writes, read before it is
/// handed to a client: a file of another kind is refused.
async fn snapshot_is(kind: DbKind, file: &Path) -> Result<()> {
    if kind == DbKind::Mysql {
        return dump_is_sql(file).await;
    }
    let head = tokio::fs::read(file)
        .await
        .map_err(|e| internal(format!("could not read the snapshot: {e}")))?;
    let magic: &[u8] = match kind {
        DbKind::Postgres => b"PGDMP",
        _ => b"SQLite format 3\0",
    };
    if head.starts_with(magic) {
        Ok(())
    } else {
        Err(ProtocolError::new(
            ErrorCode::Conflict,
            "this snapshot is not of this kind of database",
        ))
    }
}

pub(crate) async fn restore(db: &FoundDb, from: &Path) -> Result<()> {
    snapshot_is(db.info.kind, from).await?;
    if db.info.kind == DbKind::Sqlite {
        return crate::lite::restore(db, from).await;
    }
    let run = match db.info.kind {
        DbKind::Postgres => {
            let server = server(db)?;
            let mut args = os(&[
                "--clean",
                "--if-exists",
                "--no-owner",
                "--single-transaction",
                "-d",
                server.url.as_str(),
            ]);
            args.push(from.into());
            Run {
                program: "pg_restore",
                args,
                env: vec![("PGPASSWORD", server.password.clone())],
                stdin: None,
                secrets: server.secrets(),
                limit: DUMP_LIMIT,
            }
        }
        DbKind::Mysql => {
            let server = server(db)?;
            let mut args = mysql_args(&server);
            args.extend(os(&["--local-infile=0", "-D", &mysql_db(&server)?]));
            Run {
                program: "mysql",
                args,
                env: vec![("MYSQL_PWD", server.password.clone())],
                stdin: Some(from),
                secrets: server.secrets(),
                limit: DUMP_LIMIT,
            }
        }
        DbKind::Sqlite => return Err(internal("SQLite runs in Ovra itself")),
    };
    run.go().await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovra_services::protocol::db::{DbId, DbInfo};

    fn found(kind: DbKind, conn: &str) -> FoundDb {
        FoundDb {
            info: DbInfo {
                id: DbId::parse("env:DATABASE_URL").unwrap_or_else(|e| panic!("{e}")),
                kind,
                display: String::new(),
                local: true,
                missing: None,
            },
            conn: conn.into(),
        }
    }

    fn args(run: &Run<'_>) -> Vec<String> {
        run.args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn a_mysql_name_never_reads_as_an_option() {
        let my = found(DbKind::Mysql, "mysql://root@localhost/--result-file=/x");
        assert!(command(&my, "select 1", false).is_err());
        let ok = server(&found(DbKind::Mysql, "mysql://root@localhost/shop"))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(mysql_db(&ok).ok().as_deref(), Some("shop"));
    }

    #[tokio::test]
    async fn a_snapshot_of_another_kind_is_never_restored() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let file = dir.path().join("1.sqlite");
        std::fs::write(&file, b"SQLite format 3\0rest").unwrap_or_else(|e| panic!("{e}"));
        assert!(snapshot_is(DbKind::Sqlite, &file).await.is_ok());
        assert!(snapshot_is(DbKind::Postgres, &file).await.is_err());
        std::fs::write(&file, b"SQLite format 3\0x\n\\! touch /tmp/x\n")
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(snapshot_is(DbKind::Mysql, &file).await.is_err());
    }

    #[test]
    fn the_password_goes_by_environment_and_reads_are_read_only() {
        let db = found(
            DbKind::Postgres,
            "postgres://app:p%40ss@localhost:5432/app?sslmode=disable&options=-c%20x&hostaddr=10.0.0.1",
        );
        let read = command(&db, "select 1", false).unwrap_or_else(|e| panic!("{e}"));
        let line = args(&read).join(" ");
        assert!(!line.contains("p@ss") && !line.contains("p%40ss"), "{line}");
        assert!(
            !line.contains("options") && !line.contains("hostaddr"),
            "{line}"
        );
        assert!(line.contains("BEGIN TRANSACTION READ ONLY") && line.contains("sslmode=disable"));
        assert!(read.env.contains(&("PGPASSWORD", "p@ss".to_owned())));
        let plus = found(DbKind::Postgres, "postgres://app:a+b%2Bc@localhost/app");
        let plus = command(&plus, "select 1", false).unwrap_or_else(|e| panic!("{e}"));
        assert!(plus.env.contains(&("PGPASSWORD", "a+b+c".to_owned())));
        assert!(read.env.contains(&(
            "PGOPTIONS",
            "-c standard_conforming_strings=on -c default_transaction_read_only=on".to_owned()
        )));
        assert!(line.contains("SET LOCAL ROLE pg_read_all_data"));
        let write = command(&db, "delete from t", true).unwrap_or_else(|e| panic!("{e}"));
        assert!(!args(&write).join(" ").contains("READ ONLY"));
        assert!(write.env.contains(&("PGOPTIONS", PG_OPTIONS.to_owned())));

        let my = found(DbKind::Mysql, "mysql://root:pw@localhost:3307/shop");
        let read = command(&my, "select 1", false).unwrap_or_else(|e| panic!("{e}"));
        let line = args(&read);
        assert_eq!(line[0], "--no-defaults");
        assert!(line.contains(&format!(
            "--init-command={MY_MODE}, SESSION transaction_read_only = ON"
        )));
        let write = command(&my, "delete from t", true).unwrap_or_else(|e| panic!("{e}"));
        assert!(args(&write).contains(&format!("--init-command={MY_MODE}")));
        assert!(!line.join(" ").contains("pw"));
        assert!(read.env.contains(&("MYSQL_PWD", "pw".to_owned())));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_sqlite_file_swapped_for_a_link_is_refused() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let file = dir.path().join("dev.db");
        std::fs::write(&file, "").unwrap_or_else(|e| panic!("{e}"));
        let file = file.canonicalize().unwrap_or_else(|e| panic!("{e}"));
        let lite = found(DbKind::Sqlite, &file.to_string_lossy());
        assert!(run(&lite, "select 1", 10, false).await.is_ok());
        std::fs::remove_file(&file).unwrap_or_else(|e| panic!("{e}"));
        std::os::unix::fs::symlink("/etc/hostname", &file).unwrap_or_else(|e| panic!("{e}"));
        let swapped = run(&lite, "select 1", 10, false)
            .await
            .err()
            .map(|e| e.code);
        assert_eq!(swapped, Some(ErrorCode::Conflict));
    }

    #[test]
    fn outputs_become_rows() {
        let out = |text: &str| Output {
            stdout: text.into(),
            cut: false,
        };
        let pg = rows(DbKind::Postgres, &out("id,name\n1,\\N\n2,\n"), 1, false);
        assert_eq!(pg.columns, vec!["id", "name"]);
        assert_eq!(pg.rows, vec![vec![Some("1".to_owned()), None]]);
        assert!(pg.truncated);
        let changed = rows(DbKind::Postgres, &out("UPDATE 3\n"), 10, true);
        assert_eq!((changed.changed, changed.columns.len()), (Some(3), 0));
        let ddl = rows(DbKind::Postgres, &out("ALTER TABLE\n"), 10, true);
        assert_eq!((ddl.changed, ddl.columns.len()), (None, 0));
        let count = rows(DbKind::Postgres, &out("count\n3\n"), 10, true);
        assert_eq!(count.rows, vec![vec![Some("3".to_owned())]]);
        let my = rows(DbKind::Mysql, &out("a\tb\nx\\ty\tNULL\n"), 10, false);
        assert_eq!(my.rows, vec![vec![Some("x\ty".to_owned()), None]]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_real_sqlite_file_reads_writes_and_comes_back() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let file = dir.path().join("dev.db");
        std::fs::write(&file, "").unwrap_or_else(|e| panic!("{e}"));
        let file = file.canonicalize().unwrap_or_else(|e| panic!("{e}"));
        let db = found(DbKind::Sqlite, &file.to_string_lossy());
        let ok = |r: Result<DbRows>| r.unwrap_or_else(|e| panic!("{e}"));
        ok(run(
            &db,
            "create table t (id integer primary key, note text)",
            10,
            true,
        )
        .await);
        ok(run(
            &db,
            "insert into t (note) values ('a, \"b\"'), (null)",
            10,
            true,
        )
        .await);
        let read = ok(run(&db, "select id, note from t", 10, false).await);
        assert_eq!(
            read.rows,
            vec![
                vec![Some("1".into()), Some("a, \"b\"".into())],
                vec![Some("2".into()), None]
            ]
        );
        // The read-only connection refuses a change that slipped through.
        assert!(run(&db, "delete from t", 10, false).await.is_err());
        // None of the sqlite3 program's file functions exist here; no
        // ATTACH, no writable schema to plant a table in.
        for sql in [
            "select * from fsdir('/etc/hostname')",
            "select sha3_query('select 1')",
            "select readfile('/etc/hostname')",
            "select * from zipfile('/x.zip')",
            "attach '/tmp/x.db' as x",
        ] {
            assert!(run(&db, sql, 10, true).await.is_err(), "{sql}");
        }
        assert!(
            run(&db, "pragma writable_schema = on", 10, true)
                .await
                .is_ok()
        );
        let planted = run(
            &db,
            "insert into sqlite_master values ('table', 'z', 'z', 0, 'create virtual table z using zipfile(''/x.zip'')')",
            10,
            true,
        )
        .await;
        assert!(planted.is_err());
        // No value past the run's output cap is built in memory.
        assert!(
            run(&db, "select randomblob(900000000)", 10, false)
                .await
                .is_err()
        );
        let schema = schema(&db, Some("t"))
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(schema.tables[0].columns[0].name, "id");
        assert!(schema.tables[0].columns[0].key);
        let saved = dir.path().join("snaps/1.sqlite");
        assert!(
            snapshot(&db, &saved)
                .await
                .unwrap_or_else(|e| panic!("{e}"))
                > 0
        );
        ok(run(&db, "delete from t", 10, true).await);
        restore(&db, &saved).await.unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            ok(run(&db, "select count(*) from t", 10, false).await).rows[0][0].as_deref(),
            Some("2")
        );
    }
}
