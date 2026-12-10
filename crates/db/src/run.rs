//! Starts a client program: found on the login `PATH` or where the usual
//! installers put it, without a shell, with a time limit and a cap on
//! what it may write back.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use ovra_services::Result;
use ovra_services::protocol::db::DbKind;
use ovra_services::protocol::{ErrorCode, ProtocolError};
use tokio::io::AsyncReadExt;
use tokio::process::Command;

/// How long one statement or snapshot may take.
#[cfg(windows)]
const NO_FILE: &str = "NUL";
#[cfg(not(windows))]
const NO_FILE: &str = "/dev/null";

pub(crate) const LIMIT: Duration = Duration::from_secs(30);
/// Snapshots and restores of a bigger database take longer.
pub(crate) const DUMP_LIMIT: Duration = Duration::from_secs(600);
/// The most output read back; past it the client is stopped.
pub(crate) const MAX_OUTPUT: u64 = 8 * 1024 * 1024;

/// Where installers put database clients that a login `PATH` may lack.
const USUAL_DIRS: [&str; 6] = [
    "/opt/homebrew/bin",
    "/opt/homebrew/opt/libpq/bin",
    "/opt/homebrew/opt/mysql-client/bin",
    "/usr/local/bin",
    "/Applications/Postgres.app/Contents/Versions/latest/bin",
    "/usr/bin",
];

pub(crate) fn client(kind: DbKind) -> &'static str {
    match kind {
        DbKind::Postgres => "psql",
        DbKind::Mysql => "mysql",
        DbKind::Sqlite => "",
    }
}

/// `name` on the absolute directories of the login `PATH`, then the usual
/// ones. On Windows only `<name>.exe`.
pub(crate) fn program(name: &str) -> Option<PathBuf> {
    let path = ovra_services::child_path::absolute(std::env::var_os("PATH"));
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        dirs.extend(USUAL_DIRS.map(PathBuf::from));
        name.to_owned()
    };
    dirs.into_iter()
        .map(|dir| dir.join(&file))
        .find(|candidate| candidate.is_file())
}

pub(crate) fn internal(message: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::Internal, message)
}

/// What a finished client wrote.
#[derive(Debug)]
pub(crate) struct Output {
    pub(crate) stdout: String,
    /// It wrote more than [`MAX_OUTPUT`] and was stopped there.
    pub(crate) cut: bool,
}

/// One client run.
#[derive(Debug)]
pub(crate) struct Run<'a> {
    pub(crate) program: &'static str,
    pub(crate) args: Vec<OsString>,
    pub(crate) env: Vec<(&'static str, String)>,
    /// A file to read as its stdin.
    pub(crate) stdin: Option<&'a Path>,
    /// Text that must never show in an error (a password).
    pub(crate) secrets: Vec<String>,
    pub(crate) limit: Duration,
}

impl Run<'_> {
    pub(crate) async fn go(self) -> Result<Output> {
        let path = program(self.program).ok_or_else(|| {
            ProtocolError::new(
                ErrorCode::Unavailable,
                format!("{} is not installed on this computer", self.program),
            )
        })?;
        let stdin = match self.stdin {
            Some(file) => Stdio::from(
                std::fs::File::open(file)
                    .map_err(|e| internal(format!("could not open the snapshot: {e}")))?,
            ),
            None => Stdio::null(),
        };
        let mut command = Command::new(&path);
        // Only Ovra says where a client connects and how: none of the
        // person's PG*, MYSQL* variables (PGHOST, PGSERVICE, ...).
        for (key, _) in std::env::vars_os() {
            let key_text = key.to_string_lossy().to_ascii_uppercase();
            if ["PG", "MYSQL", "LIBMYSQL"]
                .iter()
                .any(|p| key_text.starts_with(p))
            {
                command.env_remove(&key);
            }
        }
        command
            .args(&self.args)
            .env(
                "PATH",
                ovra_services::child_path::absolute(std::env::var_os("PATH")),
            )
            // A client must never stop to ask for a password.
            .env("PGCONNECT_TIMEOUT", "10")
            // Nor a password the person saved for another server: a host an
            // agent named never gets one.
            .env("PGPASSFILE", NO_FILE)
            .env("MYSQL_TEST_LOGIN_FILE", NO_FILE)
            .env("PGSSLCERT", NO_FILE)
            .env("PGSSLKEY", NO_FILE)
            .envs(self.env.iter().map(|(k, v)| (*k, v.as_str())))
            .stdin(stdin)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let work = async {
            let mut child = command.spawn()?;
            let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
            let read_out = async {
                let mut bytes = Vec::new();
                if let Some(pipe) = stdout {
                    pipe.take(MAX_OUTPUT + 1).read_to_end(&mut bytes).await?;
                }
                std::io::Result::Ok(bytes)
            };
            let read_err = async {
                let mut bytes = Vec::new();
                if let Some(pipe) = stderr {
                    pipe.take(64 * 1024).read_to_end(&mut bytes).await?;
                }
                std::io::Result::Ok(bytes)
            };
            let (stdout, stderr) = tokio::join!(read_out, read_err);
            let (stdout, stderr) = (stdout?, stderr?);
            let cut = stdout.len() as u64 > MAX_OUTPUT;
            let status = if cut {
                let _ = child.kill().await;
                None
            } else {
                Some(child.wait().await?)
            };
            std::io::Result::Ok((status, stdout, stderr, cut))
        };
        let (status, stdout, stderr, cut) = tokio::time::timeout(self.limit, work)
            .await
            .map_err(|_| {
                ProtocolError::new(
                    ErrorCode::Unavailable,
                    format!(
                        "{} did not finish within {} s",
                        self.program,
                        self.limit.as_secs()
                    ),
                )
            })?
            .map_err(|e| internal(format!("could not run {}: {e}", self.program)))?;
        if status.is_some_and(|s| !s.success()) {
            let mut text = String::from_utf8_lossy(&stderr).trim().to_owned();
            for secret in self.secrets.iter().filter(|s| !s.is_empty()) {
                text = text.replace(secret.as_str(), "***");
            }
            let start = text.len().saturating_sub(1000);
            let start = (start..=text.len())
                .find(|&i| text.is_char_boundary(i))
                .unwrap_or(0);
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                said(self.program, &text[start..]),
            ));
        }
        let mut stdout = stdout;
        stdout.truncate(MAX_OUTPUT as usize);
        Ok(Output {
            stdout: String::from_utf8_lossy(&stdout).into_owned(),
            cut,
        })
    }
}

/// What the program said, named once: psql begins its own errors with
/// `psql:`, so it gets no second name in front.
fn said(program: &str, text: &str) -> String {
    if text.starts_with(&format!("{program}:")) {
        text.to_owned()
    } else {
        format!("{program}: {text}")
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_names_itself_is_named_once() {
        assert_eq!(said("psql", "psql: error: refused"), "psql: error: refused");
        assert_eq!(
            said("mysql", "ERROR 2002: no socket"),
            "mysql: ERROR 2002: no socket"
        );
    }

    #[tokio::test]
    async fn a_missing_program_says_which() {
        let run = Run {
            program: "ovra-no-such-client",
            args: Vec::new(),
            env: Vec::new(),
            stdin: None,
            secrets: Vec::new(),
            limit: LIMIT,
        };
        let error = run.go().await.err().map(|e| e.message);
        assert_eq!(
            error.as_deref(),
            Some("ovra-no-such-client is not installed on this computer")
        );
    }
}
