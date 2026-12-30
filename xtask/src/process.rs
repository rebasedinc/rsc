//! One deadline covers the command, its descendants and the last byte of captured output.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::{
    io::{self, Read},
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};
#[cfg(unix)]
use unix::Group;
#[cfg(windows)]
use windows::Group;

pub(super) const LIMIT: Duration = Duration::from_secs(600);
const CLEANUP: Duration = Duration::from_secs(5);

pub(super) fn step(label: &str, command: &mut Command) -> Result<(), String> {
    eprintln!("{label}");
    let (status, ()) = run(command, Instant::now() + LIMIT, |_| Ok(())).map_err(|e| failed(label, LIMIT, e))?;
    success(label, status)
}

fn success(label: &str, status: ExitStatus) -> Result<(), String> {
    if status.success() {
        Ok(())
    } else {
        Err(format!("{label} failed ({status})"))
    }
}

pub(super) fn output(label: &str, command: &mut Command, bytes: u64) -> Result<String, String> {
    let (status, output) = capture(label, command.stdout(Stdio::piped()), bytes)?;
    success(label, status)?;
    Ok(output)
}

/// Read the single piped stream. Some control cases require a nonzero exit status.
pub(super) fn capture(label: &str, command: &mut Command, bytes: u64) -> Result<(ExitStatus, String), String> {
    drain(label, command, LIMIT, move |pipe| {
        let mut output = String::new();
        pipe.take(bytes)
            .read_to_string(&mut output)
            .map_err(|e| e.to_string())?;
        if output.len() as u64 == bytes {
            return Err(format!("output reached the {bytes} byte limit"));
        }
        Ok(output)
    })
}

pub(super) fn drain<T: Send + 'static>(
    label: &str,
    command: &mut Command,
    limit: Duration,
    read: impl FnOnce(Box<dyn Read + Send>) -> Result<T, String> + Send + 'static,
) -> Result<(ExitStatus, T), String> {
    let end = Instant::now() + limit;
    let error = |e| failed(label, limit, e);
    let (status, reader) = run(command, end, |child| {
        let pipe: Box<dyn Read + Send> = match (child.stdout.take(), child.stderr.take()) {
            (Some(out), None) => Box::new(out),
            (None, Some(err)) => Box::new(err),
            _ => return Err(io::Error::other("expected one output pipe")),
        };
        thread::Builder::new().spawn(move || read(pipe))
    })
    .map_err(error)?;
    // A writer can outlive the direct child. Never join a blocked reader.
    until(end, || Ok(reader.is_finished().then_some(()))).map_err(error)?;
    let result = reader.join().map_err(|_| format!("{label}: output reader panicked"))?;
    Ok((status, result.map_err(|e| format!("{label}: {e}"))?))
}

fn failed(label: &str, limit: Duration, error: io::Error) -> String {
    if error.kind() == io::ErrorKind::TimedOut {
        format!("{label} exceeded {} seconds", limit.as_secs_f64())
    } else {
        format!("{label} failed. {error}")
    }
}

fn until<T>(end: Instant, mut poll: impl FnMut() -> io::Result<Option<T>>) -> io::Result<T> {
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        if let Some(result) = poll()? {
            return Ok(result);
        }
        thread::sleep(left.min(Duration::from_millis(25)));
    }
}

fn run<T>(
    command: &mut Command,
    end: Instant,
    start: impl FnOnce(&mut Child) -> io::Result<T>,
) -> io::Result<(ExitStatus, T)> {
    let (mut child, group) = Group::spawn(command)?;
    let output = start(&mut child);
    let mut child = Some(child);
    let mut status = None;
    let mut poll = || {
        if let Some(running) = &mut child {
            let Some(exit) = running.try_wait()? else {
                return Ok(None);
            };
            // Windows counts the exited process until its last handle closes.
            child = None;
            status = Some(exit);
        }
        if group.active()? { Ok(None) } else { Ok(status) }
    };
    let result = output.and_then(|value| Ok((until(end, &mut poll)?, value)));
    if let Err(error) = &result {
        group
            .stop()
            .and_then(|()| until(Instant::now() + CLEANUP, poll))
            .map_err(|e| io::Error::other(format!("{error}. Process cleanup failed. {e}")))?;
    }
    result
}

/// A launcher can exit before a worker writes its final record. A full pipe must not stop either process.
#[cfg(unix)]
#[test]
fn inherited_output() -> Result<(), String> {
    let mut shell = Command::new("sh");
    shell.args(["-c", "printf '%131072s' x; (sleep 0.1; printf end) &"]);
    let text = output("records", &mut shell, 256 << 10)?;
    assert_eq!(text, " ".repeat(131_071) + "xend");
    Ok(())
}

/// A compiler can leave an inherited pipe open or redirect it. Neither case permits work after the deadline.
#[cfg(unix)]
#[test]
fn descendant_deadline() {
    for script in ["sleep 10 &", "sleep 10 >/dev/null 2>&1 &", "sleep 10 & wait"] {
        let command = &mut Command::new("sh");
        command.args(["-c", script]).stdout(Stdio::piped());
        let result = drain("compiler", command, Duration::from_millis(400), |mut pipe| {
            io::copy(&mut pipe, &mut io::sink()).map_err(|e| e.to_string())
        });
        assert_eq!(
            result.expect_err("the compiler is still active"),
            "compiler exceeded 0.4 seconds"
        );
    }
}
