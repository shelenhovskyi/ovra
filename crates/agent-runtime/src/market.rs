//! The person's own `claude plugin` commands for the plugin marketplaces
//! (`docs/specs/plugins.md`): listing what they offer, installing one and
//! adding a marketplace. They run as the person's press, outside the
//! sandbox like their own terminal, and never with `-y`, so a plugin that
//! runs a command to install is refused by `claude` too.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use ovra_core::protocol::catalog::MarketPlugin;
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::MarketListing;
use serde_json::Value;

use crate::launch;

type Result<T> = std::result::Result<T, ProtocolError>;

/// Listing fetches the marketplaces; installing clones a repository.
const LIST_TIME: Duration = Duration::from_secs(90);
const INSTALL_TIME: Duration = Duration::from_secs(180);
/// The most output read, and of errors.
const MAX_OUTPUT: usize = 32 << 20;
const MAX_ERROR: usize = 64 << 10;

/// What the account's marketplaces offer and which of them it knows.
/// `config_dir` is the account's own folder when the person added one.
/// The offer comes from `cache` while it is fresh; which marketplaces the
/// account knows and what it installed are read each time.
pub(crate) async fn list(
    executable: &Path,
    config_dir: Option<&Path>,
    cache: &Cache,
) -> Result<MarketListing> {
    let json = match cache.get(config_dir) {
        Some(json) => json,
        None => {
            let out = run(
                executable,
                config_dir,
                &["plugin", "list", "--available", "--json"],
                LIST_TIME,
            )
            .await?;
            let json: Value = serde_json::from_str(&out).map_err(|e| {
                ProtocolError::new(
                    ErrorCode::Internal,
                    format!("claude listed plugins in a form Ovra does not know: {e}"),
                )
            })?;
            cache.put(config_dir.map(Path::to_path_buf), json.clone());
            json
        }
    };
    let dir = account(config_dir.map(Path::to_path_buf));
    let (marketplaces, installed) = tokio::task::spawn_blocking(move || match dir {
        Some(dir) => (
            known(&dir).unwrap_or_default(),
            crate::plugins::installed_ids(&dir),
        ),
        None => Default::default(),
    })
    .await
    .unwrap_or_default();
    Ok(MarketListing {
        plugins: available(&json, &installed),
        marketplaces,
    })
}

/// `claude plugin install <id> --scope user`, then the same `disable`: on
/// for nobody until the core turns it on in a project. A plugin that
/// cannot be turned off is taken out again.
pub(crate) async fn install(executable: &Path, config_dir: Option<&Path>, id: &str) -> Result<()> {
    if !plugin_id(id) {
        return Err(bad(format!("{id:?} is not a plugin id")));
    }
    let verb = |verb: &'static str| async move {
        let out = run(
            executable,
            config_dir,
            &["plugin", verb, id, "--scope", "user", "--json"],
            INSTALL_TIME,
        )
        .await?;
        outcome(&out)
    };
    // A failed or cut-off install may still have put it in, on.
    let installed = verb("install").await;
    if let Err(e) = &installed {
        let dir = account(config_dir.map(Path::to_path_buf));
        let wanted = id.to_owned();
        let there = tokio::task::spawn_blocking(move || {
            dir.is_some_and(|dir| crate::plugins::installed_ids(&dir).contains(&wanted))
        })
        .await
        .unwrap_or(true);
        if !there {
            return Err(e.clone());
        }
    }
    if let Err(e) = verb("disable").await {
        let taken_out = verb("uninstall").await.is_ok();
        return Err(ProtocolError::new(
            ErrorCode::Internal,
            if taken_out {
                format!(
                    "{id} could not be turned off, so it was taken out again: {}",
                    e.message
                )
            } else {
                format!(
                    "{id} is installed but could not be turned off, so it is on for every claude of this account; remove it with `claude plugin uninstall {id}`: {}",
                    e.message
                )
            },
        ));
    }
    installed
}

/// `claude plugin marketplace add <source>`.
pub(crate) async fn add(executable: &Path, config_dir: Option<&Path>, source: &str) -> Result<()> {
    if !source_ok(source) {
        return Err(bad(format!(
            "Ovra does not add marketplaces from {source:?}"
        )));
    }
    let out = run(
        executable,
        config_dir,
        &["plugin", "marketplace", "add", source, "--json"],
        INSTALL_TIME,
    )
    .await?;
    outcome(&out)
}

fn bad(message: String) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, message)
}

/// `name@marketplace` of letters, digits, `.`, `_` and `-`, not starting
/// with `-` (never a flag).
fn plugin_id(id: &str) -> bool {
    let part = |p: &str| {
        !p.is_empty()
            && !p.starts_with(['-', '.'])
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    id.split_once('@')
        .is_some_and(|(name, market)| part(name) && part(market))
}

/// `owner/repo` or an `https://` URL without a login.
fn source_ok(source: &str) -> bool {
    if let Some(rest) = source.strip_prefix("https://") {
        return !rest.is_empty() && !source.contains(['@', ' ', '\n', '\t']);
    }
    let mut parts = source.split('/');
    let part = |p: Option<&str>| {
        p.is_some_and(|p| {
            !p.is_empty()
                && !p.starts_with(['-', '.'])
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        })
    };
    part(parts.next()) && part(parts.next()) && parts.next().is_none()
}

/// Where a plugin may install from: a folder inside its marketplace, or
/// a GitHub, git or https source. Package managers and commands run code
/// to install.
const SOURCE_KINDS: [&str; 4] = ["github", "git", "url", "git-subdir"];

/// The `available` entries of `claude plugin list --available --json`;
/// `installed` are the account's own user-scope installs.
fn available(json: &Value, installed: &[String]) -> Vec<MarketPlugin> {
    json.get("available")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let text = |key: &str| p.get(key).and_then(Value::as_str).map(str::to_owned);
            let id = text("pluginId")?;
            let marketplace = text("marketplaceName")?;
            let source = p.get("source");
            let kind = source
                .and_then(|s| s.get("source"))
                .and_then(Value::as_str)
                .unwrap_or("path");
            let shown = match source {
                Some(Value::String(path)) => Some(path.clone()),
                Some(s) => ["repo", "url", "package"]
                    .iter()
                    .find_map(|k| s.get(k).and_then(Value::as_str))
                    .map(ovra_core::plugin_parts::without_login),
                None => None,
            };
            let kind_ok = match source {
                None | Some(Value::String(_)) => true,
                Some(_) => SOURCE_KINDS.contains(&kind),
            };
            Some(MarketPlugin {
                installed: installed.contains(&id),
                name: text("name").unwrap_or_else(|| id.split('@').next().unwrap_or(&id).into()),
                description: text("description").map(|d| ovra_core::plugin_parts::shorten(&d)),
                version: text("version"),
                source: shown,
                blocked: (!kind_ok)
                    .then(|| format!("It installs from a {kind} source, which Ovra does not use."))
                    .or_else(|| {
                        (!plugin_id(&id)).then(|| "Its name is not one Ovra passes on.".to_owned())
                    }),
                id,
                marketplace,
            })
        })
        .collect()
}

/// The marketplaces in the account's `plugins/known_marketplaces.json`,
/// each with its source as project settings name one: `owner/repo` for
/// GitHub, the URL for git and https, `kind:` and the rest for others.
fn known(account: &Path) -> Option<BTreeMap<String, String>> {
    let json = crate::plugins::json(&account.join("plugins/known_marketplaces.json"))?;
    Some(
        json.as_object()?
            .iter()
            .map(|(name, entry)| {
                let source = entry.get("source");
                let text = |key: &str| {
                    source
                        .and_then(|s| s.get(key))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                };
                let normal = match text("source") {
                    "github" => text("repo").to_owned(),
                    "git" | "url" => text("url").to_owned(),
                    kind => format!(
                        "{kind}:{}",
                        source.map(Value::to_string).unwrap_or_default()
                    ),
                };
                (name.clone(), normal)
            })
            .collect(),
    )
}

/// The last line of a `--json` command: `{"outcome": "ok"|"failed",
/// "message"}`.
fn outcome(out: &str) -> Result<()> {
    let last = out
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("");
    let json: Value = serde_json::from_str(last).unwrap_or(Value::Null);
    match json.get("outcome").and_then(Value::as_str) {
        Some("ok") => Ok(()),
        _ => Err(ProtocolError::new(
            ErrorCode::Internal,
            json.get("message")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("claude answered: {}", last.trim())),
        )),
    }
}

/// Runs `claude` with `args` in a folder of its own, not a project's, so no
/// project settings load; stdout, or why it failed.
async fn run(
    executable: &Path,
    config_dir: Option<&Path>,
    args: &[&str],
    time: Duration,
) -> Result<String> {
    // A fresh folder of Ovra's own, so no settings anyone put there load;
    // removed once `claude` exits.
    let cwd = tempfile::Builder::new()
        .prefix("ovra-claude-plugins")
        .tempdir()
        .map_err(|e| {
            ProtocolError::new(
                ErrorCode::Unavailable,
                format!("could not make a folder for claude: {e}"),
            )
        })?;
    let line = launch::line(
        executable,
        args.iter().map(Into::into).collect(),
        cwd.path(),
        config_dir,
    );
    let mut child = launch::spawnable(&line)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| {
            ProtocolError::new(
                ErrorCode::Unavailable,
                format!("could not run {}: {e}", executable.display()),
            )
        })?;
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let finished = async {
        let (stdout, stderr, status) = tokio::join!(
            capped(stdout, MAX_OUTPUT),
            capped(stderr, MAX_ERROR),
            child.wait()
        );
        (stdout, stderr, status)
    };
    let Ok((stdout, stderr, status)) = tokio::time::timeout(time, finished).await else {
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "claude took too long; try again",
        ));
    };
    let status = status.map_err(|e| {
        ProtocolError::new(
            ErrorCode::Unavailable,
            format!("claude did not exit cleanly: {e}"),
        )
    })?;
    let stdout = String::from_utf8_lossy(&stdout).into_owned();
    if !status.success() {
        // A `--json` command says why on its last line; others on stderr.
        outcome(&stdout)?;
        let stderr = String::from_utf8_lossy(&stderr);
        return Err(ProtocolError::new(
            ErrorCode::Internal,
            format!("claude exited with {status}: {}", tail(stderr.trim())),
        ));
    }
    Ok(stdout)
}

/// Up to `max` bytes of `pipe`; the rest is read and dropped, so the
/// child never blocks on a full pipe.
async fn capped<R: tokio::io::AsyncRead + Unpin>(pipe: Option<R>, max: usize) -> Vec<u8> {
    use tokio::io::AsyncReadExt;
    let Some(mut pipe) = pipe else {
        return Vec::new();
    };
    let mut kept = Vec::new();
    let mut chunk = [0u8; 8192];
    while let Ok(n) = pipe.read(&mut chunk).await {
        if n == 0 {
            break;
        }
        let room = max.saturating_sub(kept.len());
        kept.extend_from_slice(&chunk[..n.min(room)]);
    }
    kept
}

/// The end of `text`, where the reason usually is.
fn tail(text: &str) -> &str {
    const SHOWN: usize = 2000;
    let start = text.len().saturating_sub(SHOWN);
    let start = (start..text.len())
        .find(|i| text.is_char_boundary(*i))
        .unwrap_or(text.len());
    &text[start..]
}

/// How long a market listing is reused.
const KEEP: Duration = Duration::from_secs(600);

/// The last `plugin list --available` answer, for one account folder.
#[derive(Debug, Default)]
pub(crate) struct Cache(Mutex<Option<(Option<PathBuf>, Instant, Value)>>);

impl Cache {
    fn get(&self, account: Option<&Path>) -> Option<Value> {
        let kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.as_ref()
            .filter(|(dir, at, _)| dir.as_deref() == account && at.elapsed() < KEEP)
            .map(|(_, _, listing)| listing.clone())
    }

    fn put(&self, account: Option<PathBuf>, listing: Value) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((account, Instant::now(), listing));
    }

    pub(crate) fn clear(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// The account folder plugin commands use: the account's, else the
/// default one's.
pub(crate) fn account(config_dir: Option<PathBuf>) -> Option<PathBuf> {
    crate::conversations::account_dir(config_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_available_list_and_refuses_sources_that_run_code() {
        let listed = json!({
            "installed": [{"id": "b@acme"}],
            "available": [
                {"pluginId": "a@official", "name": "a", "marketplaceName": "official",
                 "source": {"source": "url", "url": "https://me:key@github.com/x/a.git?token=1"}},
                {"pluginId": "b@acme", "name": "b", "marketplaceName": "acme",
                 "description": "B", "source": {"source": "command", "command": "make"}},
                {"pluginId": "c@acme", "marketplaceName": "acme", "source": "./plugins/c"},
                {"pluginId": "-x@acme", "marketplaceName": "acme"},
                {"pluginId": "d@acme", "marketplaceName": "acme",
                 "source": {"source": "npm", "package": "d"}}
            ]
        });
        let found = available(&listed, &["a@official".to_owned()]);
        // Installed is the account's own list, not the command's.
        assert!(found[0].installed);
        assert!(!found[1].installed);
        assert_eq!(
            found[0].source.as_deref(),
            Some("https://github.com/x/a.git")
        );
        assert!(found[1].blocked.is_some());
        assert_eq!(found[2].name, "c");
        assert!(found[2].blocked.is_none());
        assert!(found[3].blocked.is_some());
        assert!(found[4].blocked.is_some());
    }

    #[test]
    fn known_marketplaces_keep_their_sources() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        std::fs::create_dir_all(dir.path().join("plugins")).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(
            dir.path().join("plugins/known_marketplaces.json"),
            json!({
                "claude-plugins-official": {"source": {"source": "github", "repo": "anthropics/claude-plugins-official"}},
                "acme": {"source": {"source": "git", "url": "https://git.example.com/m.git"}},
                "local": {"source": {"source": "directory", "path": "/tmp/m"}}
            })
            .to_string(),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let known = known(dir.path()).unwrap_or_default();
        assert_eq!(
            known.get("claude-plugins-official").map(String::as_str),
            Some("anthropics/claude-plugins-official")
        );
        assert_eq!(
            known.get("acme").map(String::as_str),
            Some("https://git.example.com/m.git")
        );
        assert!(
            known
                .get("local")
                .is_some_and(|s| s.starts_with("directory:"))
        );
    }

    #[test]
    fn errors_keep_their_end() {
        let long = format!("{}why", "é".repeat(3000));
        assert!(tail(&long).ends_with("why"));
        assert!(tail(&long).len() <= 2000);
    }

    #[test]
    fn ids_and_sources_are_never_flags() {
        assert!(plugin_id("review@claude-plugins-official"));
        for id in ["-y@x", "x@-y", "x", "a b@c", "x@y@z"] {
            assert!(!plugin_id(id), "{id}");
        }
        assert!(source_ok("acme/plugins"));
        assert!(source_ok("https://git.example.com/m.git"));
        for source in [
            "--scope",
            "a/b/c",
            "http://x",
            "https://u@x",
            "/tmp/m",
            "./m",
        ] {
            assert!(!source_ok(source), "{source}");
        }
    }

    /// A stand-in `claude` whose `disable` fails, and the log of what ran.
    #[cfg(unix)]
    fn stand_in(dir: &Path, install: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("claude");
        std::fs::write(
            &path,
            format!(
                "#!/bin/sh\necho \"$2 $PWD\" >> \"$CLAUDE_CONFIG_DIR/ran\"\n\
                 case \"$2\" in\n\
                 install) mkdir -p \"$CLAUDE_CONFIG_DIR/plugins\"; \
                 echo '{{\"plugins\":{{\"x@m\":[{{\"scope\":\"user\"}}]}}}}' > \"$CLAUDE_CONFIG_DIR/plugins/installed_plugins.json\"; {install};;\n\
                 disable) echo '{{\"outcome\":\"failed\",\"message\":\"no\"}}'; exit 1;;\n\
                 *) echo '{{\"outcome\":\"ok\"}}';;\n\
                 esac\n"
            ),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .unwrap_or_else(|e| panic!("{e}"));
        path
    }

    /// An install that cannot be turned off, even one `claude` called
    /// failed but made, is taken out again, from a folder of its own.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_plugin_that_stays_on_is_taken_out_again() {
        for answer in ["echo '{\"outcome\":\"ok\"}'", "echo 'cut off'; exit 1"] {
            let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
            let claude = stand_in(dir.path(), answer);
            let failed = install(&claude, Some(dir.path()), "x@m").await;
            assert!(failed.is_err(), "{answer}");
            let ran = std::fs::read_to_string(dir.path().join("ran")).unwrap_or_default();
            let verbs: Vec<_> = ran.lines().filter_map(|l| l.split(' ').next()).collect();
            assert_eq!(verbs, ["install", "disable", "uninstall"], "{answer}");
            assert!(ran.lines().all(|l| l.contains("ovra-claude-plugins")));
        }
    }

    #[test]
    fn json_outcomes() {
        assert!(outcome("noise\n{\"outcome\":\"ok\"}\n").is_ok());
        let failed = outcome(r#"{"outcome":"failed","message":"No such plugin"}"#);
        assert_eq!(
            failed.err().map(|e| e.message),
            Some("No such plugin".into())
        );
    }
}
