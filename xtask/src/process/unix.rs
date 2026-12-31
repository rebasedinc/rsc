//! Keep the step in a process group separate from the driver and other steps.

use std::{
    io,
    os::unix::process::CommandExt,
    process::{Child, Command},
};

pub(super) struct Group(i32);

impl Group {
    pub(super) fn spawn(command: &mut Command) -> io::Result<(Child, Self)> {
        let child = command.process_group(0).spawn()?;
        // The kernel assigns a positive pid_t. Never address the driver's group or all processes.
        let id = i32::try_from(child.id()).expect("pid_t fits in i32");
        assert!(id > 1);
        Ok((child, Self(id)))
    }

    pub(super) fn active(&self) -> io::Result<bool> {
        self.signal(0)
    }

    pub(super) fn stop(&self) -> io::Result<()> {
        self.signal(9).map(|_| ())
    }

    #[expect(unsafe_code, reason = "the stable process API cannot signal a Unix process group")]
    fn signal(&self, signal: i32) -> io::Result<bool> {
        unsafe extern "C" {
            fn kill(pid: i32, signal: i32) -> i32;
        }
        // SAFETY: kill takes two integers. The negative PID names only the group created at spawn.
        if unsafe { kill(-self.0, signal) } == 0 {
            return Ok(true);
        }
        let error = io::Error::last_os_error();
        // Darwin can report EPERM while the last member exits. Only ESRCH proves the group is gone.
        match error.raw_os_error() {
            Some(3) => Ok(false),
            Some(1) if signal == 0 => Ok(true),
            _ => Err(error),
        }
    }
}
