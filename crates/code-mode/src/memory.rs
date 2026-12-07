//! Holds the worker's memory to the script's limit, each OS its own way.
//! Best effort: where the OS refuses, the script still runs, bounded by
//! its time and call limits.

// The macOS and Windows calls below have no safe wrapper here.
#![allow(unsafe_code)]

/// Holds this process's data (heap and private mappings) to `bytes`; the
/// binary's own mappings (a whole app's libraries) do not count against the
/// script.
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn hold(bytes: u64) {
    set_data_limit(bytes);
}

#[cfg(unix)]
fn set_data_limit(bytes: u64) {
    use rustix::process::{Resource, Rlimit, setrlimit};
    let limit = Rlimit {
        current: Some(bytes),
        maximum: Some(bytes),
    };
    // A refusal leaves the limit as it was.
    let _ = setrlimit(Resource::Data, limit);
}

/// macOS does not enforce a data limit on mappings, so a thread watches
/// this process's footprint and ends it when the script goes over.
#[cfg(target_os = "macos")]
pub(crate) fn hold(bytes: u64) {
    set_data_limit(bytes);
    let _ = std::thread::Builder::new()
        .name("ovra-code-memory".to_owned())
        .stack_size(64 * 1024)
        .spawn(move || {
            loop {
                if footprint().is_some_and(|used| used > bytes) {
                    // SIGKILL, not abort: no crash report or "quit
                    // unexpectedly" dialog for the app binary.
                    // SAFETY: ends this process; nothing is touched after.
                    unsafe { libc::kill(libc::getpid(), libc::SIGKILL) };
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        });
}

/// This process's physical footprint, as Activity Monitor counts it.
#[cfg(target_os = "macos")]
fn footprint() -> Option<u64> {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v2>::zeroed();
    // SAFETY: `info` is large enough for the flavour asked for.
    let done = unsafe {
        libc::proc_pid_rusage(
            libc::getpid(),
            libc::RUSAGE_INFO_V2,
            info.as_mut_ptr().cast(),
        )
    };
    // SAFETY: filled by the call when it returns 0.
    (done == 0).then(|| unsafe { info.assume_init() }.ri_phys_footprint)
}

/// Puts this process in a job of its own whose processes may commit at
/// most `bytes` and may not start others.
#[cfg(windows)]
pub(crate) fn hold(bytes: u64) {
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
        JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: the limits struct outlives the call; the job handle is left
    // open for the life of this process, which the job must outlive.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return;
        }
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_PROCESS_MEMORY | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
        limits.BasicLimitInformation.ActiveProcessLimit = 1;
        limits.ProcessMemoryLimit = usize::try_from(bytes).unwrap_or(usize::MAX);
        if SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        ) != 0
        {
            AssignProcessToJobObject(job, GetCurrentProcess());
        }
    }
}
