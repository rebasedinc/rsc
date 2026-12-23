//! Files, paths, commands and addresses. An option of an open file counts only once.
#![warn(clippy::ip_constant, clippy::join_absolute_paths, clippy::lines_filter_map_ok)]
#![warn(clippy::nonsensical_open_options, clippy::path_buf_push_overwrite, clippy::path_ends_with_ext)]
#![warn(clippy::read_line_without_trim, clippy::seek_from_current, clippy::seek_to_start_instead_of_rewind)]
#![warn(clippy::suspicious_command_arg_space, clippy::suspicious_open_options, clippy::unbuffered_bytes)]
#![warn(clippy::verbose_file_reads)]
#![allow(unused)]
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, BufRead, BufReader};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::Command;
fn paths(base: &Path, mut p: PathBuf) {
    let _ = Ipv4Addr::new(127, 0, 0, 1);
    let _ = Ipv4Addr::new(127, 0, 0, 2);
    let _ = base.join("/tmp");
    let _ = base.join("tmp");
    p.push("/tmp");
    p.push("tmp");
    let _ = base.ends_with(".md");
    let _ = base.ends_with("readme.md");
    let _ = Command::new("echo").arg("-n hello");
    let _ = Command::new("echo").arg("hello world");
    let _ = OpenOptions::new().write(true).create(true).open(base);
    let _ = OpenOptions::new().write(true).create(true).truncate(false).open(base);
    let _ = OpenOptions::new().read(true).truncate(true).open(base);
}
fn reads(mut f: File, reader: BufReader<File>) -> io::Result<()> {
    f.seek(SeekFrom::Current(0))?;
    f.seek(SeekFrom::Start(0))?;
    f.seek(SeekFrom::Start(1))?;
    let mut buffer = Vec::new();
    f.read_to_end(&mut buffer)?;
    let _ = f.bytes();
    let _ = reader.lines().filter_map(Result::ok);
    Ok(())
}
fn input() -> io::Result<u32> {
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line.parse().unwrap())
}
fn trimmed() -> io::Result<u32> {
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line.trim().parse().unwrap())
}
fn rewind(mut f: File) {
    f.seek(SeekFrom::Start(0));
    f.seek(SeekFrom::Start(1));
}
