//! Signing an account in for sandboxed sessions
//! (`docs/specs/sandbox-sign-in.md`): where the sandbox keeps `claude` from
//! the keychain, it keeps its login in `.credentials.json` in the account's
//! folder, and the person makes that file with `claude auth login` in the
//! sandbox's sign-in profile. Ovra only checks that the file exists; it
//! never opens it and sees nothing of the exchange (ADR 0006). The one
//! thing it reads is the sign-in page's address, to open it in the
//! browser: the sandbox lets `claude` open no program, so its `BROWSER` is
//! a script that leaves the address in a file for Ovra.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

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

/// The `BROWSER` `claude` runs with the sign-in page, in the sign-in's
/// folder: it leaves the page in [`PAGE_FILE`]. (The address `claude`
/// prints instead is the one for pasting a code by hand.)
const BROWSER: &str = "ovra-open-page";

/// Where [`BROWSER`] leaves the page, in the sign-in's folder.
const PAGE_FILE: &str = "page";

/// How much of [`PAGE_FILE`] is read.
const PAGE_LIMIT: u64 = 64 * 1024;

/// How often [`PAGE_FILE`] is looked for while `claude` runs.
const PAGE_POLL: Duration = Duration::from_millis(200);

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

/// The sign-in page in a line `claude` handed its browser: an `https`
/// address on one of [`SIGN_IN_HOSTS`], with no user, port or space in it.
fn sign_in_page(line: &str) -> Option<&str> {
    let url = line.trim();
    let rest = url.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let plain = url.chars().all(|c| c.is_ascii_graphic());
    (plain && SIGN_IN_HOSTS.contains(&host)).then_some(url)
}

/// Opens the first sign-in page [`BROWSER`] left in `dir`, if there is
/// one yet; whether to stop looking: a page opened, or a file that is no
/// plain file and never will be.
fn open_left_page(dir: &Path, open_page: &OpenPage) -> bool {
    use std::io::Read;
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    // `claude` makes the file: never a link to another, nor a pipe that
    // would hold Ovra up.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        libc::O_NOFOLLOW | libc::O_NONBLOCK,
    );
    let Ok(file) = options.open(dir.join(PAGE_FILE)) else {
        return false;
    };
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return true;
    }
    let mut text = Vec::new();
    if file.take(PAGE_LIMIT).read_to_end(&mut text).is_err() {
        return false;
    }
    let page = text
        .split(|b| *b == b'\n')
        .filter_map(|line| std::str::from_utf8(line).ok())
        .find_map(sign_in_page);
    // A file still being written is looked at again.
    page.is_some_and(|url| {
        (open_page.0)(url);
        true
    })
}

/// Opens the sign-in page once [`BROWSER`] has left it in `dir`.
async fn open_sign_in_page(dir: PathBuf, open_page: OpenPage) {
    while !open_left_page(&dir, &open_page) {
        tokio::time::sleep(PAGE_POLL).await;
    }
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
    let mut line = crate::launch::line(
        executable,
        vec!["auth".into(), "login".into()],
        &std::env::temp_dir(),
        config_dir.as_deref(),
    );
    // Relative: the sandbox picks the folder, and `claude` finds it there.
    line.env
        .push(("BROWSER".into(), Some(format!("./{BROWSER}").into())));
    let state = AgentState {
        lists: &CLAUDE_LISTS,
        config_dir,
    };
    let line = sandbox.wrap_sign_in(state, network, line)?;
    let dir = line.cwd.clone();
    write_browser(&dir)?;
    let child = crate::launch::spawnable(&line)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| {
            ProtocolError::new(
                ErrorCode::Unavailable,
                format!("could not start {}: {e}", executable.display()),
            )
        })?;
    let page = tokio::spawn(open_sign_in_page(dir.clone(), open_page.clone()));
    let ended = tokio::time::timeout(SIGN_IN_TIMEOUT, child.wait_with_output()).await;
    page.abort();
    if page.await.is_err() {
        // A page left just before `claude` ended.
        open_left_page(&dir, &open_page);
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

/// What [`BROWSER`] runs: `claude` starts it in another folder, so it
/// names [`PAGE_FILE`] in `dir` in full.
fn browser_script(dir: &Path) -> String {
    let page = dir.join(PAGE_FILE).to_string_lossy().replace('\'', r"'\''");
    format!("#!/bin/sh\nprintf '%s\\n' \"$1\" >> '{page}'\n")
}

/// Puts [`BROWSER`] in the sign-in's folder `dir`: as a new file only,
/// never through a link something in the sandbox left there.
fn write_browser(dir: &Path) -> Result<()> {
    use std::io::Write;
    let path = dir.join(BROWSER);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o700).custom_flags(libc::O_NOFOLLOW);
    }
    let written = options
        .open(&path)
        .and_then(|mut file| file.write_all(browser_script(dir).as_bytes()));
    written.map_err(|e| {
        ProtocolError::new(
            ErrorCode::Internal,
            format!("cannot make {}: {e}", path.display()),
        )
    })
}

#[cfg(all(test, unix))]
mod tests;
