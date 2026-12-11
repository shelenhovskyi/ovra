//! How long the person has not used the computer: `HIDIdleTime` from
//! `ioreg` and the console's lock flag on macOS, `GetLastInputInfo` on
//! Windows, logind's idle and lock hints on Linux (`loginctl`). A locked
//! screen counts as away at once.

use std::time::Duration;

use ovra_services::Presence;

/// The real [`Presence`]. Each reading asks the system afresh.
#[derive(Debug, Default)]
pub struct SystemPresence;

impl Presence for SystemPresence {
    #[cfg(target_os = "macos")]
    fn idle_for(&self) -> Option<Duration> {
        let run = |args: &[&str]| output("/usr/sbin/ioreg", args);
        if run(&["-n", "Root", "-d1"]).is_some_and(|out| ioreg_says_locked(&out)) {
            return Some(Duration::MAX);
        }
        ioreg_idle(&run(&["-c", "IOHIDSystem", "-d", "4"])?)
    }

    #[cfg(target_os = "linux")]
    fn idle_for(&self) -> Option<Duration> {
        // `auto`: the caller's session, else the user's graphical one (a
        // process outside any session, such as a user service).
        let session = std::env::var("XDG_SESSION_ID").unwrap_or_else(|_| "auto".into());
        let fields = ["IdleHint", "IdleSinceHint", "LockedHint", "Type", "Remote"];
        let mut args = vec!["show-session", session.as_str()];
        for field in &fields {
            args.extend(["-p", field]);
        }
        logind_idle(&output("/usr/bin/loginctl", &args)?)
    }

    #[cfg(windows)]
    fn idle_for(&self) -> Option<Duration> {
        windows::idle_for()
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    fn idle_for(&self) -> Option<Duration> {
        None
    }
}

/// How long a reading may take: a hung system service (logind over
/// D-Bus) must not hold the reading thread.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const READ_TIMEOUT: Duration = Duration::from_secs(2);

/// `program`'s output, or `None` when it fails or takes longer than
/// [`READ_TIMEOUT`] (then it is killed).
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn output(program: &str, args: &[&str]) -> Option<String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < READ_TIMEOUT => {
                std::thread::sleep(Duration::from_millis(10));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    status.success().then_some(out)
}

/// `ioreg -n Root -d1` lists the console users; a locked screen shows
/// `"CGSSessionScreenIsLocked"=Yes` in the user's session.
#[cfg(any(target_os = "macos", test))]
fn ioreg_says_locked(out: &str) -> bool {
    out.contains("\"CGSSessionScreenIsLocked\"=Yes")
}

/// `"HIDIdleTime" = 1234567890` in nanoseconds, in `ioreg -c IOHIDSystem`.
#[cfg(any(target_os = "macos", test))]
fn ioreg_idle(out: &str) -> Option<Duration> {
    let line = out.lines().find(|l| l.contains("\"HIDIdleTime\""))?;
    let nanos: u64 = line.rsplit('=').next()?.trim().parse().ok()?;
    Some(Duration::from_nanos(nanos))
}

/// logind says only whether the session is idle (after the desktop's own
/// idle delay) or locked: either is away; neither is the person here. Only
/// a local graphical session (x11 or wayland, not remote) whose desktop
/// reports idleness knows: an ssh or text session never turns idle.
#[cfg(any(target_os = "linux", test))]
fn logind_idle(out: &str) -> Option<Duration> {
    let value = |key: &str| {
        out.lines()
            .find_map(|line| line.trim().strip_prefix(key)?.strip_prefix('='))
    };
    let graphical =
        matches!(value("Type"), Some("x11" | "wayland")) && value("Remote") == Some("no");
    // A desktop that never reports idleness (no idle daemon, blanking
    // off) leaves IdleSinceHint at 0: it cannot tell either.
    let reports = value("IdleHint") == Some("yes")
        || value("LockedHint") == Some("yes")
        || value("IdleSinceHint").is_some_and(|since| !matches!(since, "" | "0"));
    if !graphical || !reports {
        return None;
    }
    if value("IdleHint") == Some("yes") || value("LockedHint") == Some("yes") {
        Some(Duration::MAX)
    } else {
        Some(Duration::ZERO)
    }
}

/// `GetLastInputInfo`: the tick of the last input in this session.
#[cfg(windows)]
mod windows {
    #![allow(unsafe_code)]

    use std::time::Duration;

    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    pub(super) fn idle_for() -> Option<Duration> {
        let mut info = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        // SAFETY: `info` is a valid LASTINPUTINFO with its size set, as
        // the call requires; it only writes `dwTime`.
        if unsafe { GetLastInputInfo(&mut info) } == 0 {
            return None;
        }
        // SAFETY: no arguments; reads the system's tick count.
        let now = unsafe { GetTickCount() };
        Some(Duration::from_millis(u64::from(
            now.wrapping_sub(info.dwTime),
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_reports_idle_time_and_a_locked_screen() {
        let hid = "  | |   \"HIDIdleTime\" = 4100000000\n  | |   \"HIDKeyboardModifierMappingPairs\" = ()\n";
        assert_eq!(ioreg_idle(hid), Some(Duration::from_millis(4100)));
        assert_eq!(ioreg_idle("nothing here"), None);
        let root = "\"IOConsoleUsers\" = ({\"kCGSSessionOnConsoleKey\"=Yes,\"CGSSessionScreenIsLocked\"=Yes})";
        assert!(ioreg_says_locked(root));
        assert!(!ioreg_says_locked(
            "\"IOConsoleUsers\" = ({\"kCGSSessionOnConsoleKey\"=Yes})"
        ));
    }

    #[test]
    fn logind_hints_say_away_or_here() {
        let local = "Type=wayland\nRemote=no\nIdleSinceHint=1765400000000000\n";
        assert_eq!(
            logind_idle(&format!("{local}IdleHint=no\nLockedHint=no\n")),
            Some(Duration::ZERO)
        );
        assert_eq!(
            logind_idle(&format!("{local}IdleHint=yes\nLockedHint=no\n")),
            Some(Duration::MAX)
        );
        assert_eq!(
            logind_idle("Type=x11\nRemote=no\nIdleHint=no\nIdleSinceHint=0\nLockedHint=yes\n"),
            Some(Duration::MAX)
        );
        // A desktop that never reports idleness cannot tell.
        assert_eq!(
            logind_idle("Type=x11\nRemote=no\nIdleHint=no\nIdleSinceHint=0\nLockedHint=no\n"),
            None
        );
        // An ssh or text session never turns idle: it cannot tell.
        assert_eq!(
            logind_idle("Type=tty\nRemote=yes\nIdleHint=no\nLockedHint=no\n"),
            None
        );
        assert_eq!(logind_idle("Type=wayland\nRemote=yes\nIdleHint=no\n"), None);
        assert_eq!(logind_idle("Failed to get session"), None);
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn a_reading_that_fails_says_nothing() {
        assert_eq!(
            output("/bin/sh", &["-c", "echo here"]).as_deref(),
            Some("here\n")
        );
        assert_eq!(output("/bin/sh", &["-c", "exit 1"]), None);
        assert_eq!(output("/no/such/program", &[]), None);
    }
}
