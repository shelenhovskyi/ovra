//! Who may be on the other end of a core's socket (ADR 0040). Security code.
//!
//! A remote machine's core serves any process of its user: its client is
//! `--attach`, which relays the person's SSH login (ADR 0016). The core of
//! Ovra's own window serves only that window: a process of this user that
//! runs our own executable and no helper mode (each helper's first
//! argument starts with `-`, and some of them relay sockets). The window
//! checks its core the same way, run with [`CORE_FLAG`].
//!
//! What this does not stop, and the spec says so: a process of the same
//! user that injects code into an Ovra binary it starts (`LD_PRELOAD`,
//! `ptrace`, `DYLD_INSERT_LIBRARIES` on an ad-hoc signed build).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use tokio::net::UnixStream;

/// The first argument of Ovra's executable run as the window's core.
pub const CORE_FLAG: &str = "--ovra-core";

/// The flags Ovra's window itself takes (started at login); any other
/// flag is a helper mode's.
const SHELL_FLAGS: &[&str] = &["--at-login"];

/// Who a socket's peer must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expect {
    /// Any process of this user (a remote machine's core).
    SameUser,
    /// Ovra's own window: our executable with no helper flag.
    Shell,
    /// The window's core: our executable run with [`CORE_FLAG`].
    Core,
}

/// What a peer is, as the system says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Peer {
    pub(crate) uid: u32,
    /// Its executable; `None` when the system would not say.
    pub(crate) exe: Option<PathBuf>,
    /// Its arguments, the program's name among them: macOS cannot tell an
    /// empty name from padding, so no rule depends on where one starts.
    pub(crate) args: Vec<OsString>,
}

/// Checks the peer of `stream` before a line is read or written; the
/// reason when it is not who `expect` names.
pub fn check(stream: &UnixStream, expect: Expect) -> Result<(), &'static str> {
    let cred = stream.peer_cred().map_err(|_| "no peer credentials")?;
    let me = rustix::process::geteuid().as_raw();
    if expect == Expect::SameUser {
        return allowed(
            &Peer {
                uid: cred.uid(),
                exe: None,
                args: Vec::new(),
            },
            me,
            Path::new(""),
            expect,
        );
    }
    let own = std::env::current_exe().map_err(|_| "no own executable")?;
    let peer = describe(stream, &cred)?;
    allowed(&peer, me, &own, expect)
}

/// The decision itself, on what the system said.
pub(crate) fn allowed(
    peer: &Peer,
    me: u32,
    own: &Path,
    expect: Expect,
) -> Result<(), &'static str> {
    if peer.uid != me {
        return Err("another user");
    }
    if expect == Expect::SameUser {
        return Ok(());
    }
    let Some(exe) = &peer.exe else {
        return Err("the peer's program is unknown");
    };
    if replaced(exe) != replaced(own) {
        return Err("another program");
    }
    // Every helper mode starts with an `--ovra-*` flag; the window takes
    // only its own, and the core only its own.
    let args: Vec<_> = peer.args.iter().map(|a| a.to_string_lossy()).collect();
    let flags = || args.iter().filter(|a| a.starts_with('-'));
    match expect {
        Expect::Shell if flags().any(|a| !SHELL_FLAGS.contains(&a.as_ref())) => {
            Err("a helper of Ovra, not its window")
        }
        // Modes are chosen by the first argument after the program's name.
        Expect::Core
            if args.get(1).map(AsRef::as_ref) != Some(CORE_FLAG) || flags().count() != 1 =>
        {
            Err("not Ovra's core")
        }
        _ => Ok(()),
    }
}

/// `path` without the ` (deleted)` Linux adds once the file was replaced,
/// as an update does: the same installed program still counts.
#[cfg(target_os = "linux")]
fn replaced(path: &Path) -> &Path {
    path.to_str()
        .and_then(|p| p.strip_suffix(" (deleted)"))
        .map_or(path, Path::new)
}

#[cfg(not(target_os = "linux"))]
fn replaced(path: &Path) -> &Path {
    path
}

/// The peer's program and arguments by its pid. A process that connects,
/// forks a child to keep the socket and then execs Ovra's binary passes
/// here (the spec's residual risk).
#[cfg(target_os = "linux")]
fn describe(_: &UnixStream, cred: &tokio::net::unix::UCred) -> Result<Peer, &'static str> {
    let pid = cred.pid().ok_or("no peer process")?;
    Ok(Peer {
        uid: cred.uid(),
        exe: executable(pid),
        args: arguments(pid).ok_or("the peer's arguments are unknown")?,
    })
}

#[cfg(target_os = "linux")]
fn executable(pid: i32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

#[cfg(target_os = "linux")]
fn arguments(pid: i32) -> Option<Vec<OsString>> {
    Some(cmdline(
        &std::fs::read(format!("/proc/{pid}/cmdline")).ok()?,
    ))
}

/// The arguments in `/proc/<pid>/cmdline`, the program's name first: each
/// ends with a NUL, and empty ones count.
#[cfg(any(test, target_os = "linux"))]
pub(crate) fn cmdline(raw: &[u8]) -> Vec<OsString> {
    use std::os::unix::ffi::OsStrExt;
    let raw = raw.strip_suffix(&[0]).unwrap_or(raw);
    if raw.is_empty() {
        return Vec::new();
    }
    raw.split(|b| *b == 0)
        .map(|a| std::ffi::OsStr::from_bytes(a).to_owned())
        .collect()
}

/// An `audit_token_t`: eight words; the pid is the sixth, and the pid
/// version (raised by each exec) the eighth.
#[cfg(target_os = "macos")]
type AuditToken = [u32; 8];

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
unsafe extern "C" {
    /// libproc, in libSystem (macOS 11+): the program of the process the token names,
    /// failing once that process exited or exec'd since the token.
    fn proc_pidpath_audittoken(
        token: *mut AuditToken,
        buffer: *mut libc::c_void,
        size: u32,
    ) -> libc::c_int;
}

/// The peer as its audit token names it. Its program is read through the
/// token and checked again after its arguments are read by pid, so an
/// exec between the two is refused. The token is the peer process's as
/// of this call, not of its connect, so connect-fork-exec may still pass
/// (the spec's residual risk, as on Linux).
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn describe(stream: &UnixStream, cred: &tokio::net::unix::UCred) -> Result<Peer, &'static str> {
    use std::os::fd::AsRawFd;
    let mut token: AuditToken = [0; 8];
    let mut len =
        libc::socklen_t::try_from(std::mem::size_of::<AuditToken>()).map_err(|_| "token size")?;
    // SAFETY: `token` is writable for `len` bytes; the call writes at most that.
    let got = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERTOKEN,
            std::ptr::from_mut(&mut token).cast(),
            &mut len,
        )
    };
    if got != 0 || usize::try_from(len).ok() != Some(std::mem::size_of::<AuditToken>()) {
        return Err("no peer audit token");
    }
    let pid = i32::try_from(token[5]).map_err(|_| "bad peer pid")?;
    let exe = executable(&mut token);
    let args = arguments(pid).ok_or("the peer's arguments are unknown")?;
    if executable(&mut token).is_none() {
        return Err("the peer changed while it was checked");
    }
    Ok(Peer {
        uid: cred.uid(),
        exe,
        args,
    })
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn executable(token: &mut AuditToken) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let mut buf = vec![0u8; usize::try_from(libc::PROC_PIDPATHINFO_MAXSIZE).ok()?];
    let len = u32::try_from(buf.len()).ok()?;
    // SAFETY: `token` is a full audit token; `buf` is writable for `len`
    // bytes and the call writes at most that.
    let n = unsafe { proc_pidpath_audittoken(token, buf.as_mut_ptr().cast(), len) };
    let n = usize::try_from(n).ok().filter(|n| *n > 0)?;
    Some(PathBuf::from(std::ffi::OsStr::from_bytes(&buf[..n])))
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn arguments(pid: i32) -> Option<Vec<OsString>> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut len: libc::size_t = 0;
    // SAFETY: a size query: no buffer, `len` receives the size.
    let asked = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            std::ptr::null_mut(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if asked != 0 || len == 0 {
        return None;
    }
    let mut buf = vec![0u8; len];
    // SAFETY: `buf` is writable for `len` bytes, which the call updates.
    let read = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            buf.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if read != 0 {
        return None;
    }
    buf.truncate(len);
    procargs(&buf)
}

/// The arguments in a `KERN_PROCARGS2` answer: `argc` (native int), the
/// exec path, NUL padding, then `argc` strings, the program's name first.
/// An empty name reads as padding, so the list then holds the environment's
/// first entry last.
#[cfg(any(test, target_os = "macos"))]
pub(crate) fn procargs(raw: &[u8]) -> Option<Vec<OsString>> {
    use std::os::unix::ffi::OsStrExt;
    let (count, rest) = raw.split_first_chunk::<4>()?;
    let argc = usize::try_from(i32::from_ne_bytes(*count)).ok()?;
    let path_end = rest.iter().position(|b| *b == 0)?;
    let mut rest = &rest[path_end..];
    while let Some((0, tail)) = rest.split_first() {
        rest = tail;
    }
    let args: Vec<OsString> = rest
        .split(|b| *b == 0)
        .take(argc)
        .map(|a| std::ffi::OsStr::from_bytes(a).to_owned())
        .collect();
    if args.len() != argc || args.is_empty() {
        return None;
    }
    Some(args)
}

/// How many parents [`descends_from`] climbs before it gives up and
/// counts the peer as one of Ovra's own.
const PARENTS_MAX: usize = 64;

/// Whether process `pid` is one of `roots` or runs under one of them, its
/// parents read with `parent`. A chain too long to follow counts as under
/// one. A process that left its parent (a daemon re-parented to the first
/// process) is no longer under it: this keeps Ovra's own agents from
/// driving Ovra by accident, not one that sets out to.
pub(crate) fn descends_from(pid: i32, roots: &[i32], parent: impl Fn(i32) -> Option<i32>) -> bool {
    let mut at = pid;
    for _ in 0..PARENTS_MAX {
        if roots.contains(&at) {
            return true;
        }
        match parent(at) {
            Some(up) if up > 1 && up != at => at = up,
            _ => return false,
        }
    }
    true
}

/// The parent of process `pid`, from `/proc/<pid>/stat`: the fourth field,
/// counted after the name's closing parenthesis (a name may hold spaces).
#[cfg(target_os = "linux")]
pub(crate) fn parent(pid: i32) -> Option<i32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, rest) = stat.rsplit_once(')')?;
    rest.split_whitespace().nth(1)?.parse().ok()
}

/// The parent of process `pid`, as libproc says.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub(crate) fn parent(pid: i32) -> Option<i32> {
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let size = libc::c_int::try_from(std::mem::size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: `info` is writable for `size` bytes; the call writes at most
    // that and says how many it wrote.
    let n = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    if n != size {
        return None;
    }
    // SAFETY: the call filled all of `info`.
    let info = unsafe { info.assume_init() };
    i32::try_from(info.pbi_ppid).ok()
}

/// Elsewhere no parent is known: no peer counts as under Ovra.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(crate) fn parent(_: i32) -> Option<i32> {
    None
}
