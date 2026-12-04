//! Signing an account in for sandboxed sessions
//! (`docs/specs/sandbox-sign-in.md`): where the sandbox keeps `claude` from
//! the keychain, it keeps its login in `.credentials.json` in the account's
//! folder, and the person makes that file with `claude auth login` in the
//! sandbox's sign-in profile. Ovra only checks that the file exists; it
//! never opens it and sees nothing of the exchange (ADR 0006). The one
//! thing it reads is the sign-in page's address in what `claude` prints,
//! to open it in the browser: the sandbox lets `claude` open no program.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};

use ovra_core::protocol::agents::{AgentSetup, Billing, SetupState};
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{AgentState, ProfileNetwork, Result, Sandbox};

use crate::claude_lists::CLAUDE_LISTS;

/// The file `claude` keeps its login in without the keychain.
const LOGIN_FILE: &str = ".credentials.json";

/// How long the person has to finish signing in, in the browser.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// The hosts of a sign-in page Ovra opens; any other address `claude`
/// prints stays unopened.
const SIGN_IN_HOSTS: [&str; 4] = [
    "claude.ai",
    "claude.com",
    "platform.claude.com",
    "console.anthropic.com",
];

/// How long the output may stay open after `claude` ended.
const OUTPUT_TAIL: Duration = Duration::from_secs(1);

/// How much of `claude`'s output is searched for the sign-in page.
const OUTPUT_LIMIT: u64 = 64 * 1024;

/// Opens a page in the person's browser, outside the sandbox.
#[derive(Clone)]
pub(crate) struct OpenPage(pub(crate) Arc<dyn Fn(&str) + Send + Sync>);

impl Default for OpenPage {
    fn default() -> Self {
        Self(Arc::new(open_in_browser))
    }
}

impl std::fmt::Debug for OpenPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OpenPage")
    }
}

/// Opens `url` in the default browser, as the person's own action.
fn open_in_browser(url: &str) {
    #[cfg(target_os = "macos")]
    match tokio::process::Command::new("/usr/bin/open")
        .arg(url)
        .spawn()
    {
        // Waited for, so that it leaves no zombie behind.
        Ok(mut open) => drop(tokio::spawn(async move { open.wait().await })),
        Err(e) => tracing::warn!("could not open the sign-in page: {e}"),
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = url;
        tracing::warn!("no browser to open the sign-in page on this system");
    }
}

/// The sign-in page in a line `claude` printed: an `https` address on one
/// of [`SIGN_IN_HOSTS`], with no user, port or space in it.
fn sign_in_page(line: &str) -> Option<&str> {
    let url = line.trim();
    let rest = url.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let plain = url.chars().all(|c| c.is_ascii_graphic());
    (plain && SIGN_IN_HOSTS.contains(&host)).then_some(url)
}

/// Reads `claude`'s output and opens the first sign-in page in it, once;
/// the rest is read and dropped, so that `claude` never waits on a full
/// pipe.
async fn open_sign_in_page(output: impl AsyncRead + Unpin, open_page: OpenPage) {
    let mut lines = BufReader::new(output.take(OUTPUT_LIMIT));
    let mut line = Vec::new();
    while matches!(lines.read_until(b'\n', &mut line).await, Ok(1..)) {
        // A line that is no text is no page, but later lines still count.
        if let Some(url) = std::str::from_utf8(&line).ok().and_then(sign_in_page) {
            (open_page.0)(url);
            break;
        }
        line.clear();
    }
    let mut rest = lines.into_inner().into_inner();
    let _ = tokio::io::copy(&mut rest, &mut tokio::io::sink()).await;
}

/// `setup` as sandboxed sessions see it, where the sandbox keeps the login
/// in a file: the file of the account folder `account` decides, whatever
/// `claude auth status` found outside the sandbox (in the keychain, which
/// sandboxed sessions never read). A login that is no Claude subscription
/// (an API key, a cloud provider) needs no file; other states come from the
/// program itself and stay.
pub(crate) fn sandboxed(
    mut setup: AgentSetup,
    sandbox: &dyn Sandbox,
    account: Option<&Path>,
) -> AgentSetup {
    let subscription = matches!(setup.billing, None | Some(Billing::Subscription));
    let checked = matches!(setup.state, SetupState::Ready | SetupState::SignedOut);
    if !(checked && subscription && sandbox.login_in_file()) {
        return setup;
    }
    if has_login(account) {
        setup.state = SetupState::Ready;
        setup.billing = Some(Billing::Subscription);
    } else {
        setup.state = SetupState::SignedOutInSandbox;
        setup.billing = None;
    }
    setup
}

/// Whether the account folder `account` holds a login file: whether it
/// exists, nothing more.
fn has_login(account: Option<&Path>) -> bool {
    account.is_some_and(|dir| dir.join(LOGIN_FILE).is_file())
}

/// Runs `executable auth login` for the account folder `config_dir`
/// (`None`: the default one) in the sandbox's sign-in profile, opens the
/// sign-in page it prints with `open_page` and waits for it to end. On
/// failure, `claude`'s own message; nothing it prints is passed on
/// otherwise.
pub(crate) async fn run(
    executable: &Path,
    sandbox: &dyn Sandbox,
    config_dir: Option<PathBuf>,
    network: ProfileNetwork,
    open_page: OpenPage,
) -> Result<()> {
    if !sandbox.login_in_file() {
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "Claude keeps its own login here: run claude in a terminal to sign in",
        ));
    }
    // The sandbox runs it in an empty folder of its own choosing.
    let line = crate::launch::line(
        executable,
        vec!["auth".into(), "login".into()],
        &std::env::temp_dir(),
        config_dir.as_deref(),
    );
    let state = AgentState {
        lists: &CLAUDE_LISTS,
        config_dir,
    };
    let line = sandbox.wrap_sign_in(state, network, line)?;
    let mut child = crate::launch::spawnable(&line)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| {
            ProtocolError::new(
                ErrorCode::Unavailable,
                format!("could not start {}: {e}", executable.display()),
            )
        })?;
    let page = child
        .stdout
        .take()
        .map(|stdout| tokio::spawn(open_sign_in_page(stdout, open_page)));
    let ended = tokio::time::timeout(SIGN_IN_TIMEOUT, child.wait_with_output()).await;
    // The rest of the output, unless a program `claude` left running holds
    // it open.
    if let Some(mut page) = page
        && tokio::time::timeout(OUTPUT_TAIL, &mut page).await.is_err()
    {
        page.abort();
    }
    let output = match ended {
        Err(_) => {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "Signing in took more than 10 minutes and was stopped. Try again.",
            ));
        }
        Ok(Err(e)) => {
            return Err(ProtocolError::new(
                ErrorCode::Internal,
                format!("claude auth login did not exit cleanly: {e}"),
            ));
        }
        Ok(Ok(output)) => output,
    };
    if output.status.success() {
        return Ok(());
    }
    let said = crate::tail(&String::from_utf8_lossy(&output.stderr));
    let said = said.trim();
    Err(ProtocolError::new(
        ErrorCode::Unavailable,
        if said.is_empty() {
            format!("claude auth login exited with {}", output.status)
        } else {
            said.to_owned()
        },
    ))
}

#[cfg(all(test, unix))]
mod tests;
