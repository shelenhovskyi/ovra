//! Finds the databases a work dir names: `.env` files, compose files and
//! SQLite files (`docs/specs/databases.md`, "Finding databases").

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ovra_core::protocol::db::{DbId, DbInfo, DbKind};
use ovra_core::services::FoundDb;
use url::Url;

const ENV_FILES: [&str; 3] = [".env", ".env.local", ".env.development"];
const COMPOSE_FILES: [&str; 4] = [
    "docker-compose.yml",
    "docker-compose.yaml",
    "compose.yml",
    "compose.yaml",
];
const SQLITE_DIRS: [&str; 6] = ["", "db", "data", "prisma", "instance", "storage"];
const SQLITE_EXTS: [&str; 3] = ["sqlite", "sqlite3", "db"];
/// Files bigger than this are not read for names.
const MAX_FILE: u64 = 256 * 1024;

pub(crate) async fn find(dir: &Path) -> Vec<FoundDb> {
    let mut found: Vec<FoundDb> = Vec::new();
    let mut push = |db: Option<FoundDb>| {
        if let Some(db) = db
            && !found.iter().any(|f| f.info.id == db.info.id)
        {
            found.push(db);
        }
    };
    for file in ENV_FILES {
        let Some(text) = read(&dir.join(file)).await else {
            continue;
        };
        for (key, value) in env_pairs(&text) {
            let named =
                key == "DATABASE_URL" || key.ends_with("_DATABASE_URL") || key.ends_with("_DB_URL");
            if named {
                push(from_url(dir, &format!("env:{key}"), &value));
            }
        }
    }
    for file in COMPOSE_FILES {
        if let Some(text) = read(&dir.join(file)).await {
            for db in compose(dir, &text) {
                push(Some(db));
            }
        }
    }
    for sub in SQLITE_DIRS {
        let Ok(mut entries) = tokio::fs::read_dir(dir.join(sub)).await else {
            continue;
        };
        let mut names = Vec::new();
        while let Ok(Some(entry)) = entries.next_entry().await {
            let is_file = entry.file_type().await.is_ok_and(|t| t.is_file());
            let name = entry.file_name().to_string_lossy().into_owned();
            let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
            if is_file && ext.is_some_and(|e| SQLITE_EXTS.contains(&e.as_str())) {
                names.push(name);
            }
        }
        names.sort();
        for name in names {
            let rel = if sub.is_empty() {
                name
            } else {
                format!("{sub}/{name}")
            };
            push(sqlite(dir, &format!("file:{rel}"), &dir.join(&rel)));
        }
    }
    for db in &mut found {
        db.info.missing = missing(db.info.kind);
    }
    found
}

async fn read(path: &Path) -> Option<String> {
    let meta = tokio::fs::symlink_metadata(path).await.ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return None;
    }
    tokio::fs::read_to_string(path).await.ok()
}

/// `KEY=value` lines of a `.env` file, with `export`, quotes and comments.
pub(crate) fn env_pairs(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            let line = line.strip_prefix("export ").unwrap_or(line);
            if line.starts_with('#') {
                return None;
            }
            let (key, value) = line.split_once('=')?;
            let value = value.trim();
            let value = match value.chars().next() {
                Some(q @ ('"' | '\'')) => value[1..].split(q).next().unwrap_or(""),
                _ => value.split(" #").next().unwrap_or(value).trim(),
            };
            Some((key.trim().to_owned(), value.to_owned()))
        })
        .collect()
}

fn from_url(dir: &Path, id: &str, value: &str) -> Option<FoundDb> {
    let id = DbId::parse(id).ok()?;
    let lower = value.to_ascii_lowercase();
    if lower.starts_with("sqlite:") || lower.starts_with("file:") {
        let path = value.split_once(':')?.1;
        let path = path.trim_start_matches("//");
        let path = path.split('?').next().unwrap_or(path);
        let path = if Path::new(path).is_absolute() {
            PathBuf::from(path)
        } else {
            dir.join(path)
        };
        return sqlite_found(dir, id, &path);
    }
    let url = Url::parse(value).ok()?;
    let kind = match url.scheme() {
        "postgres" | "postgresql" => DbKind::Postgres,
        "mysql" | "mariadb" => DbKind::Mysql,
        _ => return None,
    };
    // libpq takes several hosts, in the URL and in `host` parameters: the
    // database is local only when every one is this computer or a socket.
    let this_computer = |h: &str| {
        matches!(h, "" | "localhost" | "127.0.0.1" | "[::1]" | "::1") || h.starts_with('/')
    };
    let hosts: Vec<String> = std::iter::once(url.host_str().unwrap_or("").to_owned())
        .chain(
            url.query_pairs()
                .filter(|(k, _)| k == "host")
                .map(|(_, v)| v.into_owned()),
        )
        .collect();
    // One host only: with a list, libpq moves on to the next when the first
    // fails, so a check and the run could reach different servers.
    if hosts.len() > 2 || hosts.iter().any(|h| h.contains(',')) {
        return None;
    }
    // A socket in the work dir is a server the agent could run itself.
    // Read as the system reads it: `..` and links resolved; a socket folder
    // that cannot be resolved counts as inside.
    let real_dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_owned());
    let socket_inside = |h: &str| {
        h.starts_with('/')
            && std::fs::canonicalize(h)
                .map_or(true, |p| p.starts_with(&real_dir) || p.starts_with(dir))
    };
    let local = hosts
        .iter()
        .all(|h| this_computer(h.trim()) && !socket_inside(h.trim()))
        && !url.host_str().unwrap_or("").starts_with('/');
    let mut shown = url.clone();
    let _ = shown.set_password(None);
    // Every parameter that says where and how the client connects is
    // shown: the line names the connection for the person and for the
    // project's switch on it (`DatabaseChanges`), so a weaker `sslmode`
    // is another connection.
    let host_params: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| k == "host" || k == "port" || k == "sslmode")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    shown.set_query(None);
    if !host_params.is_empty() {
        shown.query_pairs_mut().extend_pairs(host_params);
    }
    Some(FoundDb {
        info: DbInfo {
            id,
            kind,
            display: shown.to_string(),
            local,
            missing: None,
        },
        conn: value.to_owned(),
    })
}

fn sqlite(dir: &Path, id: &str, path: &Path) -> Option<FoundDb> {
    sqlite_found(dir, DbId::parse(id).ok()?, path)
}

/// A SQLite file is local only when it, links resolved, lies in `dir`.
/// The client gets the resolved path, and refuses it if it has become a
/// link since (`clients::sqlite_file`).
fn sqlite_found(dir: &Path, id: DbId, path: &Path) -> Option<FoundDb> {
    let resolved = path.canonicalize().ok();
    let inside = match (dir.canonicalize(), &resolved) {
        (Ok(dir), Some(path)) => path.starts_with(dir),
        _ => false,
    };
    let display = path
        .strip_prefix(dir)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned();
    Some(FoundDb {
        info: DbInfo {
            id,
            kind: DbKind::Sqlite,
            display,
            local: inside,
            missing: None,
        },
        conn: resolved
            .unwrap_or_else(|| path.to_owned())
            .to_string_lossy()
            .into_owned(),
    })
}

/// Database services of a compose file that publish their port, reached
/// at `localhost:<published port>`. A small reader for the usual shape,
/// not a YAML parser: anything else is left out.
pub(crate) fn compose(dir: &Path, text: &str) -> Vec<FoundDb> {
    #[derive(Default)]
    struct Service {
        image: String,
        ports: Vec<String>,
        env: BTreeMap<String, String>,
    }
    let mut services: Vec<(String, Service)> = Vec::new();
    let mut in_services = false;
    let mut service_indent = None;
    let mut section = "";
    for raw in text.lines() {
        let line = raw.split(" #").next().unwrap_or(raw);
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        let trimmed = line.trim();
        if indent == 0 {
            in_services = trimmed == "services:";
            service_indent = None;
            continue;
        }
        if !in_services {
            continue;
        }
        let service_level = *service_indent.get_or_insert(indent);
        if indent == service_level {
            if let Some(name) = trimmed.strip_suffix(':') {
                services.push((
                    name.trim_matches(['"', '\'']).to_owned(),
                    Service::default(),
                ));
            }
            section = "";
            continue;
        }
        let Some((_, service)) = services.last_mut() else {
            continue;
        };
        let unquote = |s: &str| s.trim().trim_matches(['"', '\'']).to_owned();
        if let Some(rest) = trimmed.strip_prefix("- ") {
            match section {
                "ports" => service.ports.push(unquote(rest)),
                "environment" => {
                    if let Some((k, v)) = rest.split_once('=') {
                        service.env.insert(unquote(k), unquote(v));
                    }
                }
                _ => {}
            }
            continue;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        match (section, key) {
            (_, "image") => service.image = unquote(value),
            (_, "ports" | "environment") if value.is_empty() => {
                section = if key == "ports" {
                    "ports"
                } else {
                    "environment"
                };
            }
            ("environment", _) => {
                service.env.insert(key.to_owned(), unquote(value));
            }
            _ => section = "",
        }
    }
    services
        .into_iter()
        .filter_map(|(name, s)| {
            let image = s
                .image
                .rsplit('/')
                .next()
                .unwrap_or("")
                .split(':')
                .next()
                .unwrap_or("");
            let (kind, inner, scheme) = match image {
                "postgres" | "postgis" => (DbKind::Postgres, "5432", "postgres"),
                "mysql" | "mariadb" => (DbKind::Mysql, "3306", "mysql"),
                _ => return None,
            };
            let published = s.ports.iter().find_map(|p| {
                let parts: Vec<&str> = p.split('/').next().unwrap_or(p).split(':').collect();
                match parts.as_slice() {
                    [host, container] if *container == inner => Some((*host).to_owned()),
                    [ip, host, container]
                        if *container == inner
                            && matches!(*ip, "127.0.0.1" | "0.0.0.0" | "localhost") =>
                    {
                        Some((*host).to_owned())
                    }
                    _ => None,
                }
            })?;
            let port: u16 = published.parse().ok()?;
            let env = |k: &str| s.env.get(k).cloned();
            let (user, password, db) = match kind {
                DbKind::Postgres => (
                    env("POSTGRES_USER").unwrap_or_else(|| "postgres".into()),
                    env("POSTGRES_PASSWORD").unwrap_or_default(),
                    env("POSTGRES_DB")
                        .or_else(|| env("POSTGRES_USER"))
                        .unwrap_or_else(|| "postgres".into()),
                ),
                _ => match env("MYSQL_USER").or_else(|| env("MARIADB_USER")) {
                    Some(user) => (
                        user,
                        env("MYSQL_PASSWORD")
                            .or_else(|| env("MARIADB_PASSWORD"))
                            .unwrap_or_default(),
                        env("MYSQL_DATABASE")
                            .or_else(|| env("MARIADB_DATABASE"))
                            .unwrap_or_default(),
                    ),
                    None => (
                        "root".into(),
                        env("MYSQL_ROOT_PASSWORD")
                            .or_else(|| env("MARIADB_ROOT_PASSWORD"))
                            .unwrap_or_default(),
                        env("MYSQL_DATABASE")
                            .or_else(|| env("MARIADB_DATABASE"))
                            .unwrap_or_default(),
                    ),
                },
            };
            // A value from the environment (`${PASSWORD}`) is not known here.
            if [&user, &password, &db].iter().any(|v| v.contains('$')) {
                return None;
            }
            let mut url = Url::parse(&format!("{scheme}://localhost:{port}/")).ok()?;
            url.set_username(&user).ok()?;
            if !password.is_empty() {
                url.set_password(Some(&password)).ok()?;
            }
            url.set_path(&db);
            from_url(dir, &format!("compose:{name}"), url.as_str())
        })
        .collect()
}

/// The client a kind needs, when this computer lacks it.
fn missing(kind: DbKind) -> Option<String> {
    if kind == DbKind::Sqlite {
        return None;
    }
    let name = crate::run::client(kind);
    crate::run::program(name).is_none().then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_files_name_urls() {
        let pairs = env_pairs(
            "# db\nexport DATABASE_URL=\"postgres://a:p@localhost/app\"\nX=1 # note\nREDIS='r'\n",
        );
        assert_eq!(
            pairs,
            vec![
                ("DATABASE_URL".into(), "postgres://a:p@localhost/app".into()),
                ("X".into(), "1".into()),
                ("REDIS".into(), "r".into()),
            ]
        );
    }

    #[test]
    fn urls_say_local_and_never_show_the_password() {
        let dir = Path::new("/w");
        let found = |v| from_url(dir, "env:DATABASE_URL", v);
        let local = found("postgresql://app:s3cret@localhost:5432/app?sslmode=disable");
        let local = local.unwrap_or_else(|| panic!("found"));
        assert!(local.info.local);
        assert_eq!(
            local.info.display,
            "postgresql://app@localhost:5432/app?sslmode=disable"
        );
        // Where it connects is all shown: the line names the connection.
        let port = found("postgres://u:p@db.example.com/app?port=6543&sslmode=require");
        assert_eq!(
            port.map(|f| f.info.display),
            Some("postgres://u@db.example.com/app?port=6543&sslmode=require".to_owned())
        );
        assert!(found("mysql://u:p@127.0.0.1/db").is_some_and(|f| f.info.local));
        assert!(found("postgres://u:p@db.example.com/app").is_some_and(|f| !f.info.local));
        assert!(
            found("postgres://u@localhost/app?host=db.example.com").is_some_and(|f| !f.info.local)
        );
        // A socket folder that cannot be resolved counts as inside the work
        // dir: on Windows `/tmp` names no folder.
        let tmp_socket = found("postgres://u@localhost/app?host=/tmp");
        assert!(tmp_socket.is_some_and(|f| f.info.local == cfg!(unix)));
        assert!(found("postgres://u@localhost/app?host=/tmp,evil.example.com").is_none());
        assert!(found("postgres://u@localhost/app?host=/tmp&host=/var/run").is_none());
        assert!(found("postgres://u@localhost/app?host=/w/s").is_some_and(|f| !f.info.local));
        assert!(found("postgres://u@localhost,evil.example.com/app").is_none_or(|f| !f.info.local));
        assert!(found("redis://localhost").is_none());
        assert!(found("not a url").is_none());
    }

    #[test]
    fn compose_services_with_published_ports() {
        let text = r#"
services:
  db:
    image: postgres:16
    environment:
      POSTGRES_USER: app
      POSTGRES_PASSWORD: "pw"
      POSTGRES_DB: shop
    ports:
      - "5433:5432"
  cache:
    image: redis
    ports: ["6379:6379"]
  mysql:
    image: mysql:8
    environment:
      - MYSQL_ROOT_PASSWORD=root
      - MYSQL_DATABASE=app
    ports:
      - 127.0.0.1:3307:3306
  hidden:
    image: postgres
  secret:
    image: postgres
    environment:
      POSTGRES_PASSWORD: ${PG_PASSWORD}
    ports:
      - "5434:5432"
volumes:
  data:
"#;
        let found = compose(Path::new("/w"), text);
        let shown: Vec<(&str, &str, bool)> = found
            .iter()
            .map(|f| (f.info.id.as_str(), f.info.display.as_str(), f.info.local))
            .collect();
        assert_eq!(
            shown,
            vec![
                ("compose:db", "postgres://app@localhost:5433/shop", true),
                ("compose:mysql", "mysql://root@localhost:3307/app", true),
            ]
        );
        assert_eq!(found[0].conn, "postgres://app:pw@localhost:5433/shop");
    }

    #[tokio::test]
    async fn sqlite_files_inside_the_work_dir_are_local() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = dir.path();
        std::fs::create_dir_all(root.join("prisma")).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(root.join("prisma/dev.db"), "").unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(root.join("notes.txt"), "").unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(root.join(".env"), "APP_DB_URL=sqlite:///elsewhere/x.db\n")
            .unwrap_or_else(|e| panic!("{e}"));
        let found = find(root).await;
        let shown: Vec<(&str, bool)> = found
            .iter()
            .map(|f| (f.info.id.as_str(), f.info.local))
            .collect();
        assert_eq!(
            shown,
            vec![("env:APP_DB_URL", false), ("file:prisma/dev.db", true)]
        );
    }
}
