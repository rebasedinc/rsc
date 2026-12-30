//! Assign a suspended child to a private job before it can start a descendant.

use std::{
    io,
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
        process::{ChildExt, CommandExt},
    },
    process::{Child, Command},
    ptr,
};

// JOBOBJECT_BASIC_ACCOUNTING_INFORMATION in winnt.h.
#[derive(Default)]
#[repr(C)]
struct Accounting {
    times: [i64; 4],
    faults: u32,
    total: u32,
    active: u32,
    terminated: u32,
}

#[expect(unsafe_code, reason = "these kernel32 entry points control a Windows job")]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(attributes: RawHandle, name: *const u16) -> RawHandle;
    fn AssignProcessToJobObject(job: RawHandle, child: RawHandle) -> i32;
    fn ResumeThread(thread: RawHandle) -> u32;
    fn QueryInformationJobObject(
        job: RawHandle,
        class: i32,
        data: *mut Accounting,
        len: u32,
        returned: *mut u32,
    ) -> i32;
    fn TerminateJobObject(job: RawHandle, code: u32) -> i32;
}

pub(super) struct Group(OwnedHandle);

impl Group {
    #[expect(unsafe_code, reason = "assign the child to a job before the first instruction")]
    pub(super) fn spawn(command: &mut Command) -> io::Result<(Child, Self)> {
        const CREATE_SUSPENDED: u32 = 4;
        // SAFETY: null arguments create an unnamed job with a non-inheritable handle.
        let raw = unsafe { CreateJobObjectW(ptr::null_mut(), ptr::null()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the call gave us sole ownership of this non-null handle.
        let job = Self(unsafe { OwnedHandle::from_raw_handle(raw) });
        let mut child = command.creation_flags(CREATE_SUSPENDED).spawn()?;
        // SAFETY: the job, child and main thread handles stay live for both calls.
        if unsafe {
            AssignProcessToJobObject(raw, child.as_raw_handle()) == 0
                || ResumeThread(child.main_thread_handle().as_raw_handle()) == u32::MAX
        } {
            let error = io::Error::last_os_error();
            child.kill()?;
            super::until(std::time::Instant::now() + super::CLEANUP, || child.try_wait())?;
            return Err(error);
        }
        Ok((child, job))
    }

    #[expect(unsafe_code, reason = "query the live process count of this job")]
    pub(super) fn active(&self) -> io::Result<bool> {
        const BASIC_ACCOUNTING: i32 = 1;
        let mut data = Accounting::default();
        let len = u32::try_from(size_of::<Accounting>()).expect("fixed accounting record");
        // SAFETY: the live job writes one accounting record to a buffer of the required size.
        if unsafe {
            QueryInformationJobObject(
                self.0.as_raw_handle(),
                BASIC_ACCOUNTING,
                &raw mut data,
                len,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(data.active != 0)
    }

    #[expect(unsafe_code, reason = "terminate every process in this job")]
    pub(super) fn stop(&self) -> io::Result<()> {
        // SAFETY: the handle belongs to this job and stays live through termination.
        if unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}
