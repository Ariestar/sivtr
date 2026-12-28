//! Per-run process tree isolation for the ACP launcher.
//!
//! Each ACP child owns one isolated platform group. Cancellation, timeout and
//! drop terminate only that group so descendants that inherited stdout cannot
//! keep the JSON-RPC pipe open or outlive the run.

#[cfg(unix)]
pub(super) use unix::ProcessTree;

#[cfg(unix)]
mod unix {
    use std::io;
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command};

    /// Process group whose id is the spawned child's pid.
    pub(crate) struct ProcessTree {
        pgid: u32,
    }

    impl ProcessTree {
        pub(crate) fn configure(command: &mut Command) {
            command.process_group(0);
        }

        pub(crate) fn attach(child: &Child) -> io::Result<Self> {
            Ok(Self { pgid: child.id() })
        }

        pub(crate) fn terminate(&self) {
            let Ok(pgid) = i32::try_from(self.pgid) else {
                return;
            };
            if pgid <= 0 {
                return;
            }
            // SAFETY: a negative pid targets only the process group created
            // for this child; the group id comes from `setpgid` at spawn.
            let _ = unsafe { libc::kill(-pgid, libc::SIGKILL) };
        }
    }
}

#[cfg(windows)]
pub(super) use windows::ProcessTree;

#[cfg(windows)]
mod windows {
    use std::io;
    use std::mem::size_of;
    use std::os::windows::io::AsRawHandle;
    use std::process::{Child, Command};
    use std::ptr;

    use winapi::um::handleapi::CloseHandle;
    use winapi::um::jobapi2::{
        AssignProcessToJobObject, CreateJobObjectW, SetInformationJobObject, TerminateJobObject,
    };
    use winapi::um::winnt::{
        JobObjectExtendedLimitInformation, HANDLE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    /// Job object holding the ACP child and every descendant it starts.
    pub(crate) struct ProcessTree {
        job: HANDLE,
    }

    // SAFETY: the job handle is a kernel handle that may be used from any
    // thread; access is serialized by the owning `Mutex`.
    unsafe impl Send for ProcessTree {}

    impl ProcessTree {
        pub(crate) fn configure(_command: &mut Command) {}

        pub(crate) fn attach(child: &Child) -> io::Result<Self> {
            // SAFETY: unnamed job creation with null attributes.
            let job = unsafe { CreateJobObjectW(ptr::null_mut(), ptr::null()) };
            if job.is_null() {
                return Err(io::Error::last_os_error());
            }
            let tree = Self { job };
            // SAFETY: zeroed POD Win32 limit structure, fully initialized
            // before the call.
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: valid job handle, struct pointer and byte size.
            let configured = unsafe {
                SetInformationJobObject(
                    tree.job,
                    JobObjectExtendedLimitInformation,
                    ptr::addr_of_mut!(limits).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            };
            if configured == 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: both handles are valid; the child handle comes from
            // `CreateProcess` with full access.
            let assigned = unsafe { AssignProcessToJobObject(tree.job, child.as_raw_handle()) };
            if assigned == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(tree)
        }

        pub(crate) fn terminate(&self) {
            // SAFETY: job is owned and valid until `Drop`.
            let _ = unsafe { TerminateJobObject(self.job, 1) };
        }
    }

    impl Drop for ProcessTree {
        fn drop(&mut self) {
            // SAFETY: closes the owned job handle; the kill-on-close limit
            // also tears down any process still associated with it.
            let _ = unsafe { CloseHandle(self.job) };
        }
    }
}
