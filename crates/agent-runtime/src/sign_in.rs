//! Signing an account in for sandboxed sessions
//! (`docs/specs/sandbox-sign-in.md`): where the sandbox keeps `claude` from
//! the keychain, it keeps its login in `.credentials.json` in the account's
//! folder, and the person makes that file with `claude auth login` in the
//! sandbox's sign-in profile. Ovra only checks that the file exists; it
//! never opens it and sees nothing of the exchange (ADR 0006).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use ovra_core::protocol::agents::{AgentSetup, Billing, SetupState};
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{AgentState, ProfileNetwork, Result, Sandbox};

use crate::claude_lists::CLAUDE_LISTS;

/// The file `claude` keeps its login in without the keychain.
const LOGIN_FILE: &str = ".credentials.json";

/// How long the person has to finish signing in, in the browser.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// `setup` as sandboxed sessions see it: signed out where the sandbox keeps
/// the login in a file and the account folder `account` has none. A login
/// that is no Claude subscription (an API key, a cloud provider) needs no
/// file; other states come from the program itself and stay.
pub(crate) fn sandboxed(
    mut setup: AgentSetup,
    sandbox: &dyn Sandbox,
    account: Option<&Path>,
) -> AgentSetup {
    let subscription = matches!(setup.billing, None | Some(Billing::Subscription));
    let checked = matches!(setup.state, SetupState::Ready | SetupState::SignedOut);
    if checked && subscription && sandbox.login_in_file() && !has_login(account) {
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
/// (`None`: the default one) in the sandbox's sign-in profile and waits
/// for it to end. On failure, `claude`'s own message; nothing it prints is
/// passed on otherwise.
pub(crate) async fn run(
    executable: &Path,
    sandbox: &dyn Sandbox,
    config_dir: Option<PathBuf>,
    network: ProfileNetwork,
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
    let output = match tokio::time::timeout(SIGN_IN_TIMEOUT, child.wait_with_output()).await {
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
