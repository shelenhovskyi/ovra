//! The worker's own confinement on Linux, applied before the script's
//! thread starts, so it and everything it runs inherit it. The interpreter
//! asks Ovra for everything outside it; should a bug in it let a script
//! reach the system itself, this leaves no files, no network and no new
//! programs (`docs/specs/code-mode.md`, "Isolation").

use std::collections::BTreeMap;

use landlock::{
    ABI, Access as _, AccessFs, AccessNet, CompatLevel, Compatible as _, Ruleset, RulesetAttr as _,
    Scope,
};
use seccompiler::{
    BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter,
    SeccompRule, TargetArch, sock_filter,
};

/// The newest Landlock rules Ovra knows; older kernels apply what they can.
const ABI_WANTED: ABI = ABI::V6;

/// Refused with `EPERM`: files, other programs, sockets, other processes
/// and the kernel surfaces a script never needs. Files are refused here
/// too, so a kernel without Landlock still opens none.
const DENIED: &[i64] = &[
    libc::SYS_openat,
    libc::SYS_openat2,
    libc::SYS_open_by_handle_at,
    libc::SYS_execve,
    libc::SYS_execveat,
    libc::SYS_socket,
    libc::SYS_socketpair,
    libc::SYS_connect,
    libc::SYS_bind,
    libc::SYS_listen,
    libc::SYS_accept,
    libc::SYS_accept4,
    libc::SYS_ptrace,
    libc::SYS_process_vm_readv,
    libc::SYS_process_vm_writev,
    libc::SYS_pidfd_open,
    libc::SYS_pidfd_getfd,
    libc::SYS_pidfd_send_signal,
    libc::SYS_kill,
    libc::SYS_tkill,
    libc::SYS_rt_sigqueueinfo,
    libc::SYS_rt_tgsigqueueinfo,
    libc::SYS_unshare,
    libc::SYS_setns,
    libc::SYS_mount,
    libc::SYS_keyctl,
    libc::SYS_add_key,
    libc::SYS_request_key,
    libc::SYS_bpf,
    libc::SYS_perf_event_open,
    libc::SYS_userfaultfd,
    libc::SYS_io_uring_setup,
    libc::SYS_io_uring_enter,
    libc::SYS_io_uring_register,
];

/// The calls of [`DENIED`] that only x86_64 has.
#[cfg(target_arch = "x86_64")]
const DENIED_X86_64: &[i64] = &[
    libc::SYS_open,
    libc::SYS_creat,
    libc::SYS_fork,
    libc::SYS_vfork,
];
#[cfg(not(target_arch = "x86_64"))]
const DENIED_X86_64: &[i64] = &[];

/// `tgkill` only for this process's own threads (an abort signals itself).
fn other_process() -> Result<SeccompRule, seccompiler::BackendError> {
    let me = u64::from(std::process::id());
    SeccompCondition::new(0, SeccompCmpArgLen::Dword, SeccompCmpOp::Ne, me)
        .and_then(|c| SeccompRule::new(vec![c]))
}

/// The bit that marks an x32 system call on x86_64; every one is refused.
const X32: u32 = 0x4000_0000;

/// Confines this process; returns what could not be applied. The open
/// standard input and output stay usable.
pub(crate) fn apply() -> Result<(), String> {
    landlock().map_err(|e| e.to_string())?;
    for program in programs().map_err(|e| e.to_string())? {
        seccompiler::apply_filter(&program).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// No file opens, no TCP and no reach outside this process's own
/// sockets and signals, where the kernel can enforce them.
fn landlock() -> Result<(), landlock::RulesetError> {
    Ruleset::default()
        .set_compatibility(CompatLevel::BestEffort)
        .handle_access(AccessFs::from_all(ABI_WANTED))?
        .handle_access(AccessNet::from_all(ABI_WANTED))?
        .scope(Scope::from_all(ABI_WANTED))?
        .create()?
        .restrict_self()?;
    Ok(())
}

fn programs() -> Result<Vec<BpfProgram>, seccompiler::Error> {
    let arch = TargetArch::try_from(std::env::consts::ARCH)?;
    let mut denied: BTreeMap<i64, Vec<SeccompRule>> = DENIED
        .iter()
        .chain(DENIED_X86_64)
        .map(|&nr| (nr, Vec::new()))
        .collect();
    denied.insert(libc::SYS_tgkill, vec![other_process()?]);
    // `clone` only for a thread: a new process is refused.
    let process = SeccompCondition::new(
        0,
        SeccompCmpArgLen::Qword,
        SeccompCmpOp::MaskedEq(libc::CLONE_THREAD as u64),
        0,
    )
    .and_then(|c| SeccompRule::new(vec![c]))?;
    denied.insert(libc::SYS_clone, vec![process]);
    let eperm = SeccompFilter::new(
        denied,
        SeccompAction::Allow,
        SeccompAction::Errno(libc::EPERM as u32),
        arch,
    )?;
    // `clone3` passes its flags in memory, where a filter cannot look:
    // `ENOSYS` makes the C library fall back to `clone`, which is checked.
    let clone3 = BTreeMap::from([(libc::SYS_clone3, Vec::new())]);
    let enosys = SeccompFilter::new(
        clone3,
        SeccompAction::Allow,
        SeccompAction::Errno(libc::ENOSYS as u32),
        arch,
    )?;
    let mut programs = vec![eperm.try_into()?, enosys.try_into()?];
    if arch == TargetArch::x86_64 {
        programs.push(no_x32());
    }
    Ok(programs)
}

/// On x86_64: `EPERM` for every call numbered `X32` or above. The filters
/// above check the architecture, which x32 shares with x86_64.
fn no_x32() -> BpfProgram {
    const LD_ABS: u16 = 0x20; // BPF_LD | BPF_W | BPF_ABS
    const JGE: u16 = 0x05 | 0x30; // BPF_JMP | BPF_JGE | BPF_K
    const RET: u16 = 0x06; // BPF_RET | BPF_K
    const ALLOW: u32 = 0x7fff_0000;
    const ERRNO: u32 = 0x0005_0000;
    let op = |code, jt, jf, k| sock_filter { code, jt, jf, k };
    vec![
        // `seccomp_data.nr` is at offset 0.
        op(LD_ABS, 0, 0, 0),
        op(JGE, 0, 1, X32),
        op(RET, 0, 0, ERRNO | libc::EPERM as u32),
        op(RET, 0, 0, ALLOW),
    ]
}

#[cfg(test)]
mod tests {
    /// Set for the child that confines itself in [`a_confined_worker_has_no_files_network_or_programs`].
    const CHILD: &str = "OVRA_CODE_CONFINE_CHILD";

    #[test]
    fn the_filters_compile_for_this_machine() {
        let programs = super::programs().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            programs.len(),
            2 + usize::from(cfg!(target_arch = "x86_64"))
        );
    }

    #[test]
    fn a_confined_worker_has_no_files_network_or_programs() {
        if std::env::var_os(CHILD).is_some() {
            let applied = super::apply();
            let file = std::fs::read("/proc/self/status").is_ok();
            let net = std::net::TcpListener::bind("127.0.0.1:0").is_ok();
            let program = std::process::Command::new("/bin/true").status().is_ok();
            // The parent's descriptors through a pidfd.
            let parent = std::os::unix::process::parent_id();
            let pidfd = rustix::process::pidfd_open(
                rustix::process::Pid::from_raw(parent.cast_signed()).unwrap_or_else(|| panic!()),
                rustix::process::PidfdFlags::empty(),
            )
            .is_ok();
            let thread = std::thread::spawn(|| 1).join().ok() == Some(1);
            println!(
                "result applied={} file={file} net={net} program={program} pidfd={pidfd} thread={thread}",
                applied.is_ok()
            );
            return;
        }
        let exe = std::env::current_exe().unwrap_or_else(|e| panic!("{e}"));
        let out = std::process::Command::new(exe)
            .args([
                "--exact",
                "confine::tests::a_confined_worker_has_no_files_network_or_programs",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap_or_else(|e| panic!("{e}"));
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            text.contains(
                "result applied=true file=false net=false program=false pidfd=false thread=true"
            ),
            "{text}"
        );
    }
}
