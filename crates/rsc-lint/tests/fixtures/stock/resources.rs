#![allow(unused)]
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, BufRead, BufReader};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::Command;
fn paths(base: &Path, mut p: PathBuf) {
    let _ = io::Error::new(io::ErrorKind::Other, "bad");
    let _ = io::Error::new(io::ErrorKind::NotFound, "absent");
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
