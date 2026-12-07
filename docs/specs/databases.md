# Databases for agents (items 26, 27)

Status: accepted 2026-12-06. The owner took items 26 (the project's
database) and 27 (snapshot before a migration) from the agent tools page
(`agent-tools-2026-12-06`). Tool group: `database`.

## Problem

An agent that changes a schema, a query or a migration cannot look at the
data it works on: it guesses the tables from the code, or asks the person to
run `psql` and paste the answer. Every such paste is a step done by hand. A
migration that goes wrong leaves the person's local data broken, with no way
back but restoring it by hand.

## What changes

A new crate, `crates/db` (`Databases`, a trait in `services.rs` with a fake),
finds the work dir's databases and runs the person's own client programs:
`psql`, `mysql` (and `pg_dump`/`pg_restore`, `mysqldump` for snapshots).
Ovra installs nothing; a missing program says which one. SQLite files are
read by the SQLite library Ovra already carries (`ovra-store`), not by the
`sqlite3` program, whose extra functions (`fsdir`, `zipfile`,
`sha3_query`) reach the computer's files and `-safe` does not close.

### Finding databases

In the caller's work dir (a worker's copy, or the project folder):

- `.env`, `.env.local`, `.env.development`: `DATABASE_URL` and any other
  key ending in `_DATABASE_URL` or `_DB_URL` whose value is a
  `postgres://`, `postgresql://`, `mysql://`, `mariadb://` or `sqlite:`/
  `file:` URL.
- `docker-compose.yml`, `compose.yml` (and `.yaml`): a service whose image
  is `postgres`, `mysql` or `mariadb` with a published port, read with its
  `POSTGRES_*` / `MYSQL_*` environment as `localhost:<published port>`.
- SQLite files (`*.sqlite`, `*.sqlite3`, `*.db`) at the top of the work dir
  and in `db/`, `data/`, `prisma/`, `instance/`, `storage/`.

Each found database gets an id from where it was found (`env:DATABASE_URL`,
`compose:db`, `file:prisma/dev.db`), its kind, a display line with the
password taken out, and whether it is **local**: a host of `localhost`,
`127.0.0.1`, `::1`, a Unix socket, or a SQLite file inside the work dir.
Everything else is **remote**. The password never leaves the crate's
process call: it goes to the client by environment (`PGPASSWORD`,
`MYSQL_PWD`), never on a command line, in a protocol message, in an event,
in the history or in an error.

### Tools (workers only, like the simulator's)

- `db_list` — the found databases.
- `db_schema {db, table?}` — tables with their columns, or one table's
  columns, indexes and foreign keys.
- `db_query {db, sql, limit?}` — one reading statement; rows come back
  wrapped in `<untrusted>` (data, never instructions), at most 500 rows and
  64 KB, saying when cut.
- `db_exec {db, sql}` — one changing statement (a migration step, a fix of
  test data). Research and planning sessions never change a database.
- `db_snapshot {db, label?}` and `db_restore {db, snapshot}` (item 27).

### What asks and what does not

Following the standing principle (default = what Claude's auto mode
allows), local work is free and remote work asks:

|                                  | local                                                        | remote                                                                 |
| -------------------------------- | ------------------------------------------------------------ | ---------------------------------------------------------------------- |
| `db_list`                        | free                                                         | free (no connection)                                                   |
| first use of a server connection | the person once per project and connection                   | —                                                                      |
| `db_schema`                      | free                                                         | the person once per database and task                                  |
| `db_query`                       | free                                                         | the person once per database and task (Bypass: free)                   |
| `db_exec`, `db_restore`          | free from Work alone up; below it the person, like a command | the person every time, with the statement (Bypass or the switch: free) |
| `db_snapshot`                    | free                                                         | the person once per database and task                                  |

An agent can write `.env` and compose files in its own folder, so a
connection it names is not the person's until they say so: the first use
of each local server connection (Postgres, MySQL; the whole connection
string) asks once per project, "Let agents use the database ...". When
that connection's user may reach files or programs where the database
runs (a Postgres superuser or member of a superuser or server-file role,
the usual user of a local Postgres; a MySQL user with FILE or SUPER, or
any role), the card says so: no statement check holds such a user. A
changed connection asks again; remote reads are allowed per connection
too. A URL with several hosts is not offered, nor is a socket inside the
work dir counted as local. SQLite files inside the work dir need no card.
Bypass does not ask.

A remote connection has its own switch, "Allow changes to this database":
the project rule `DatabaseChanges` whose match is the connection as Ovra
shows it (`postgres://app@db.example.com:5432/app`, every host, port and
`sslmode` parameter included, no password). "Always allow" on a change
card turns it on; it then lets agents read and change that connection
without asking.
A deny rule refuses agents that database, even under Bypass. Off by
default, as Claude's auto mode also stops writes to databases it does not
own. A changed host, port, user or database name is another connection.

The ask is the usual approval card (`ask_person`), titled like "Read the
remote database env:DATABASE_URL (db.example.com)" or "Change the remote
database ... : <first line of the statement>".

`db_query` must read and only read, by two checks that each hold alone:

1. **One reading statement.** Ovra strips comments and quoted text and
   refuses more than one statement, a backslash outside quotes (`psql` and
   `mysql` meta-commands such as `\!`), a leading `.` (`sqlite3`
   dot-commands), and a first word other than `SELECT`, `WITH`, `EXPLAIN`,
   `SHOW`, `TABLE`, `VALUES`, `DESCRIBE`/`DESC` or a reading `PRAGMA`.
2. **A read-only connection.** Postgres runs with
   `default_transaction_read_only=on`; MySQL starts the session with
   `SET SESSION TRANSACTION READ ONLY`; SQLite opens the file with
   `-readonly`. So a `WITH ... DELETE` or a writing function still fails.

`db_exec` takes one statement too (the same splitter) whose first word is
`INSERT`, `UPDATE`, `DELETE`, `MERGE`, `REPLACE`, `WITH`, `TRUNCATE`,
`RENAME`, `COMMENT`, or `CREATE`/`ALTER`/`DROP` of a table, index, view,
sequence, schema, type, domain, trigger, policy or column. Code, roles,
servers, extensions and settings (`DO`, `CREATE FUNCTION`, `ALTER SYSTEM`,
`GRANT`, `SET`, `INSTALL PLUGIN` ...) are for the agent's own commands,
where its access level decides.

Every statement, reading or not, is refused when it names a function or
word that reaches files, programs, other servers, the server's settings,
or runs SQL given as text (`pg_read_file`, `lo_export`, `COPY ... PROGRAM`,
`set_config`, `query_to_xml`, `dblink`, `LOAD_FILE`, `INTO OUTFILE`,
`load_extension` ...), however it is written (`pg_catalog.pg_read_file`,
`"pg_read_file"`). For MySQL, a line starting with a client command
(`system`, `connect`, `tee`, `delimiter` ...) is refused, quoted or not.

The checker's reading of quotes is pinned on the server: Postgres runs
with `standard_conforming_strings=on`, MySQL with `NO_BACKSLASH_ESCAPES`
and `ANSI_QUOTES` taken out of `sql_mode`. Even then, a Postgres role that may
read files reads as `pg_read_all_data`, which may not; Postgres before 14 has no such
role, and such a read is refused there. Names spelled with `U&` are
refused; a name holds every non-ASCII character, as Postgres reads it.

SQLite runs on a defensive connection (no `writable_schema`, SQL stored
in the file is not trusted to call functions, no `ATTACH`, no extensions,
read-only and `query_only` for reads, 30 s), on the file's resolved path,
refused if it has become a link, and opened with `nofollow`. Clients run without a shell, without the
person's rc files (`psql -X`, `mysql --no-defaults`), without any of the
person's `PG*`/`MYSQL*` variables, without saved passwords (`PGPASSFILE`
and `MYSQL_TEST_LOGIN_FILE` point at nothing) or client certificates,
and with a 30 s timeout. A MySQL database name may not start with `-`,
and a MySQL name may not hold a backslash (clients and server split such
a line differently). The `sqlite3` program's file and SQL-running
functions stay on the denylist too. A Postgres URL
keeps only `sslmode`, `application_name`, `connect_timeout`, `host` and
`port`; a database is local only when every host it names (a list in the
URL or in `host`) is this computer or a socket outside the work dir (links and `..`
resolved).

Database clients run outside the agent's sandbox, as the person's own
`psql` would. What a statement could reach is held by the checks above.

### Snapshots (item 27)

`db_snapshot` saves a copy into Ovra's data
(`<data>/db-snapshots/<project>/<time>-<n>.<ext>`): `pg_dump -Fc`,
`mysqldump --single-transaction`, or a SQLite `.backup`. Before a
`db_exec` on a local database whose statement changes the schema (`CREATE`,
`ALTER`, `DROP`, `RENAME`, `TRUNCATE`), Ovra takes one by itself when the
task has none of that database yet. The tab shows "Snapshot before
migration · Undo"; Undo is `db_restore` for the person. A project keeps its
last 5 snapshots per database; older ones are deleted as new ones come.
A snapshot goes back only into the connection it came from: when the
database's id names another connection by now, restore and Undo refuse.
The file is checked to be of its kind (Postgres archive, SQLite file, or a
MySQL dump without client commands) before a client reads it.

### The Data tab

A side tab, shown only when the work dir has a database (like the
Simulator tab). It lists the agent's statements of the task, newest first,
each with its result table (or "N rows changed", or its error), and the
databases found as a one-line chip row to choose from. The person can run
a statement of their own from a field at the top: theirs is never
checked or asked about, they are the person. Before one of theirs that
is not a plain read runs on a local database, Ovra takes a snapshot
("Before your statement"), so it can be undone like an agent's (persona
round 12, 7A). Snapshot lines show there with Undo.

## Protocol

`db.*` (`crates/core/src/protocol/db.rs`): `db.list {project, session?}`,
`db.history {project, session?}`, `db.run {project, session?, db, sql}`,
`db.restore {project, session?, snapshot}`; event `db.changed
{project, session?}` when the history or snapshots change.

## Not in this step

Remote databases through an SSH tunnel, connection strings typed into
Settings, MongoDB/Redis, a schema diagram. Each can come later behind the
same trait.
