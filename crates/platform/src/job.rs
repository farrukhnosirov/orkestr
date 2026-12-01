//! Process containment for supervised helper processes (feature `job`).
//!
//! On Windows a [`ProcessJob`] is a Job Object with
//! `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` and an optional memory cap for the
//! whole tree (`JOB_OBJECT_LIMIT_JOB_MEMORY`): every process started by an
//! assigned process joins the job, [`ProcessJob::terminate`] (or dropping the
//! handle) ends the whole tree at once, with no spawn race. Allocations past
//! the cap fail inside the process (it usually crashes with an out-of-memory
//! error; the supervisor sees an exit).
//!
//! Elsewhere the job is a stub: [`ProcessJob::supported`] is `false`, memory
//! caps are not applied and callers kill the process group instead
//! (`process::isolate_command` makes the child a group leader).

use crate::error::PlatformResult;

/// Limits of a [`ProcessJob`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct JobLimits {
    /// Max committed memory of all processes in the job, in bytes (`None` = no cap).
    pub memory_bytes: Option<u64>,
}

/// A Job Object (Windows) containing a supervised process tree.
#[derive(Debug)]
pub struct ProcessJob {
    /// Job handle as an integer (raw handles are not `Send`).
    #[cfg(windows)]
    handle: isize,
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, QueryInformationJobObject,
        SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_JOB_MEMORY,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE};

    fn last_error(what: &str) -> crate::error::PlatformError {
        crate::error::PlatformError::Io(std::io::Error::other(format!("{what}: {}", std::io::Error::last_os_error())))
    }

    const INFO_LEN: u32 = std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;

    pub(super) fn create(memory_bytes: Option<u64>) -> Result<isize, crate::error::PlatformError> {
        // SAFETY: null security attributes and name are allowed; the returned
        // handle is owned by the caller (closed in `close`), null on failure.
        let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if job.is_null() {
            return Err(last_error("CreateJobObjectW"));
        }
        // SAFETY: plain-old-data struct, all-zero is a valid "no limits" value.
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if let Some(bytes) = memory_bytes {
            info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_JOB_MEMORY;
            info.JobMemoryLimit = usize::try_from(bytes).unwrap_or(usize::MAX);
        }
        // SAFETY: `job` is a valid job handle; `info` lives across the call and
        // `INFO_LEN` is its exact size.
        let ok = unsafe {
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, std::ptr::from_ref(&info).cast(), INFO_LEN)
        };
        if ok == 0 {
            let err = last_error("SetInformationJobObject");
            close(job as isize);
            return Err(err);
        }
        Ok(job as isize)
    }

    pub(super) fn assign(job: isize, pid: u32) -> Result<(), crate::error::PlatformError> {
        // SAFETY: OpenProcess takes plain values; the handle is checked and
        // closed exactly once below.
        let process = unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid) };
        if process.is_null() {
            return Err(last_error("OpenProcess"));
        }
        // SAFETY: both handles are valid for the duration of the call.
        let ok = unsafe { AssignProcessToJobObject(job as HANDLE, process) };
        let err = (ok == 0).then(|| last_error("AssignProcessToJobObject"));
        // SAFETY: `process` was opened above and is not used afterwards.
        unsafe { CloseHandle(process) };
        err.map_or(Ok(()), Err)
    }

    pub(super) fn terminate(job: isize) -> Result<(), crate::error::PlatformError> {
        // SAFETY: `job` is a valid job handle owned by the caller.
        if unsafe { TerminateJobObject(job as HANDLE, 1) } == 0 {
            return Err(last_error("TerminateJobObject"));
        }
        Ok(())
    }

    pub(super) fn peak_memory(job: isize) -> Option<u64> {
        // SAFETY: zeroed POD out-parameter of the exact size passed below.
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: `job` is valid; `info` is writable and `INFO_LEN` bytes long.
        let ok = unsafe {
            QueryInformationJobObject(
                job as HANDLE,
                JobObjectExtendedLimitInformation,
                std::ptr::from_mut(&mut info).cast(),
                INFO_LEN,
                std::ptr::null_mut(),
            )
        };
        (ok != 0).then_some(info.PeakJobMemoryUsed as u64)
    }

    pub(super) fn close(job: isize) {
        // SAFETY: called once per handle (from `Drop` or the error path of `create`).
        unsafe { CloseHandle(job as HANDLE) };
    }
}

impl ProcessJob {
    /// Whether jobs contain process trees on this OS (Windows only).
    #[must_use]
    pub const fn supported() -> bool {
        cfg!(windows)
    }

    /// Creates a job with `limits`; closing it kills every member.
    ///
    /// # Errors
    /// Win32 failure (Windows); never elsewhere.
    pub fn new(limits: JobLimits) -> PlatformResult<Self> {
        #[cfg(windows)]
        {
            Ok(Self { handle: imp::create(limits.memory_bytes)? })
        }
        #[cfg(not(windows))]
        {
            let _ = limits;
            Ok(Self {})
        }
    }

    /// Puts the running process `pid` (and its future children) into the job.
    ///
    /// # Errors
    /// The process is gone or cannot be opened (Windows); never elsewhere.
    pub fn assign(&self, pid: u32) -> PlatformResult<()> {
        #[cfg(windows)]
        {
            imp::assign(self.handle, pid)
        }
        #[cfg(not(windows))]
        {
            let _ = pid;
            Ok(())
        }
    }

    /// Kills every process of the job (Windows; no-op elsewhere).
    ///
    /// # Errors
    /// Win32 failure.
    pub fn terminate(&self) -> PlatformResult<()> {
        #[cfg(windows)]
        {
            imp::terminate(self.handle)
        }
        #[cfg(not(windows))]
        {
            Ok(())
        }
    }

    /// Peak committed memory of the job in bytes (Windows only).
    #[must_use]
    pub fn peak_memory(&self) -> Option<u64> {
        #[cfg(windows)]
        {
            imp::peak_memory(self.handle)
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
}

impl Drop for ProcessJob {
    fn drop(&mut self) {
        #[cfg(windows)]
        imp::close(self.handle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_kills_its_tree() {
        let job = ProcessJob::new(JobLimits { memory_bytes: Some(256 * 1024 * 1024) }).unwrap();
        #[cfg(windows)]
        let mut child = std::process::Command::new("cmd").args(["/C", "ping -n 30 127.0.0.1 >NUL"]).spawn().unwrap();
        #[cfg(not(windows))]
        let mut child = std::process::Command::new("sh").args(["-c", "sleep 30"]).spawn().unwrap();
        job.assign(child.id()).unwrap();
        if ProcessJob::supported() {
            job.terminate().unwrap();
            let status = child.wait().unwrap();
            assert!(!status.success());
            assert!(job.peak_memory().is_some());
        } else {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
