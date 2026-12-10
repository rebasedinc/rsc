//! Bound the execution time of a compiler witness and capture its diagnostic.

use std::{
    fs, io,
    path::Path,
    process::{Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

pub(super) fn run(command: &mut Command, log: &Path) -> io::Result<(ExitStatus, String)> {
    let mut child = command.stdout(Stdio::null()).stderr(fs::File::create(log)?).spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok((status, fs::read_to_string(log)?));
        }
        if start.elapsed() >= Duration::from_secs(30) {
            child.kill()?;
            child.wait()?;
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "macro witness exceeded 30 seconds",
            ));
        }
        thread::sleep(Duration::from_millis(10));
    }
}
