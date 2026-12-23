//! An I/O amount that nothing reads, and `set_readonly` on another type.
#![warn(clippy::unused_io_amount, clippy::permissions_set_readonly_false)]
#![allow(unused)]
use std::io::{self, BufRead, Read, Write};
use std::fs::{self, File, Permissions};
use std::path::{Path, PathBuf};
fn a01(w: &mut dyn Write) { w.write(b"x").unwrap(); }
fn a02(w: &mut (dyn Write + Send)) { w.write(b"x").unwrap(); }
fn a03(mut w: Box<dyn Write>) { w.write(b"x").unwrap(); }
fn a04(mut w: impl Write) { w.write(b"x").unwrap(); }
fn a05(w: &mut impl Write) { w.write(b"x").unwrap(); }
fn a06<W>(w: &mut W) where W: Write + ?Sized { w.write(b"x").unwrap(); }
fn a07<R: BufRead>(r: &mut R) { r.read(&mut [0]).unwrap(); }
fn a08(f: &mut File) -> io::Result<()> { f.write(b"x")?; f.read(&mut [0])?; Ok(()) }
fn a09() -> io::Result<()> { let mut f = File::open("x")?; f.read(&mut [0])?; Ok(()) }
fn a10() -> io::Result<()> { let mut f = File::create("x").unwrap(); f.write(b"x").ok(); Ok(()) }
fn a11(v: &mut Vec<u8>) { v.write(b"x").unwrap(); }
fn a12(mut v: &[u8]) { v.read(&mut [0]).unwrap(); }
fn a13(mut v: &mut [u8]) { v.write(b"x").unwrap(); }
struct Own;
impl Own { fn write(&self, b: &[u8]) -> Result<usize, ()> { Ok(1) } }
fn a14(o: Own) { o.write(b"x").unwrap(); }
struct Imp;
impl Write for Imp { fn write(&mut self, b: &[u8]) -> io::Result<usize> { self.write(b"y").unwrap(); Ok(1) } fn flush(&mut self) -> io::Result<()> { self.write(b"y").unwrap(); Ok(()) } }
fn a15(mut o: Imp) { o.write(b"x").unwrap(); }
impl Imp { fn b01(&mut self) { self.write(b"x").unwrap(); } }
trait Spi { fn write(&mut self, b: &[u8]) -> Result<usize, ()>; }
fn a16<S: Spi>(s: &mut S) { s.write(b"x").unwrap(); }
trait More: Write { fn b02(&mut self) { self.write(b"x").unwrap(); } }
fn a17<M: More>(m: &mut M) { m.write(b"x").unwrap(); }
struct Held<W: Write> { w: W, b: Box<dyn Write>, f: File }
impl<W: Write> Held<W> { fn b03(&mut self) { self.w.write(b"x").unwrap(); self.b.write(b"x").unwrap(); self.f.write(b"x").unwrap(); } }
fn a18(w: &mut dyn Write) { if let Ok(_) = w.write(b"x") {} }
fn a19(w: &mut dyn Write) { if let Ok(_) = w.write(b"x") {} else { return; } }
fn a20(w: &mut dyn Write) { if let Err(_) = w.write(b"x") {} }
fn a21(w: &mut dyn Write) { match w.write(b"x") { Err(e) => {} Ok(_) => {} } }
fn a22(w: &mut dyn Write) { match w.write(b"x") { Err(e) => panic!(), Ok(_) => {} } }
fn a23(w: &mut dyn Write) { match w.write(b"x") { Err(e) if true => {} Ok(_) => {} _ => {} } }
fn a24(w: &mut dyn Write) { match w.write(b"x") { Err(..) => {} Ok(_) => {} } }
fn a25(w: &mut dyn Write) { match w.write(b"x") { Ok(..) => {} Err(_) => {} }; }
fn a26(w: &mut dyn Write) -> bool { w.write(b"x").is_ok() }
fn a27(w: &mut dyn Write) { w.write(b"x"); }
fn a28(w: &mut dyn Write) { let _ = w.write(b"x"); }
fn a29(w: &mut dyn Write) { (w.write(b"x")).unwrap(); }
fn a30(w: &mut dyn Write) { (w.write(b"x").unwrap()); }
fn a31(w: &mut dyn Write) { if true { w.write(b"x").unwrap(); } }
fn a32(w: &mut dyn Write) { let f = || { w.write(b"x").unwrap(); }; }
fn a33(w: &mut dyn Write) { w.write(b"x").map(|_| ()).unwrap(); }
fn a34(w: &mut dyn Write) { if let Ok(_) = w.write(b"x") {}; w.write(b"x").expect("x"); }
fn a35(w: &mut dyn Write) { w.write(b"x").unwrap_or(1); }
fn a36(w: &mut dyn Write) { match w.write(b"x").ok() { Some(_) => {} None => {} } }
fn a37(w: &mut dyn Write) { match w.write(b"x") { Ok(_) => { unreachable!() } Err(_) => {} } }
fn a38(w: &mut dyn Write) { match w.write(b"x") { Ok(_) => { unreachable!(); } Err(_) => {} } }
fn a39(w: &mut dyn Write) -> io::Result<()> { fn g(w: &mut dyn Write) { w.write(b"x").unwrap(); } g(w); Ok(()) }
fn a40() { io::stdout().write(b"x").unwrap(); }
fn a41(w: &mut dyn Write) { unsafe { w.write(b"x").unwrap(); } }
fn a42(w: &mut dyn Write) { match w.write(b"x") { Ok(_) => {} Err(_) => {} } a27(w); }
fn a43(w: &mut dyn Write) { if let Ok(_) = w.write(b"x") {} a27(w); }
fn p01(p: &Path) { let mut q = p.metadata().unwrap().permissions(); q.set_readonly(false); }
fn p02(p: &Path) -> io::Result<()> { let mut q = fs::metadata(p)?.permissions(); q.set_readonly(false); Ok(()) }
fn p03(q: &mut Permissions) { q.set_readonly(false); }
fn p04(mut q: Permissions) { q.set_readonly(false); (q).set_readonly((false)); q.set_readonly(true); }
fn p05(p: PathBuf) { let mut q = p.symlink_metadata().unwrap().permissions(); q.set_readonly(false); }
fn p06(f: File) { f.metadata().unwrap().permissions().set_readonly(false); }
fn p07(p: &str) -> io::Result<()> { let mut q = std::fs::metadata(p)?.permissions(); q.set_readonly(false); fs::set_permissions(p, q) }
fn p08(f: File) { fn g(mut q: Permissions) { q.set_readonly(false); } }
struct Pp { q: Permissions }
impl Pp { fn b04(&mut self) { self.q.set_readonly(false); } }
