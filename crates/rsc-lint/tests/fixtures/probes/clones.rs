//! Copies of a value: the type that the method selects, the layers of references and the place of the call decide.
#![warn(clippy::clone_on_copy, clippy::clone_on_ref_ptr, clippy::cloned_instead_of_copied)]
#![warn(clippy::implicit_clone, clippy::inefficient_to_string, clippy::iter_cloned_collect)]
#![warn(clippy::map_clone, clippy::option_as_ref_cloned, clippy::suspicious_to_owned, clippy::unnecessary_to_owned)]
#![warn(clippy::useless_asref, clippy::redundant_iter_cloned, clippy::iter_overeager_cloned)]
#![allow(unused, noop_method_call)]
use std::{borrow::Cow, collections::{HashMap, HashSet, VecDeque}, ffi::{CString, OsStr, OsString}, path::{Path, PathBuf}, rc::{Rc, Weak}, sync::Arc};
#[derive(Clone, Copy)] struct Span { end: usize }
impl Span { fn width(self) -> usize { self.end } fn wide(&self) -> bool { self.end > 1 } }
#[derive(Clone, Copy)] struct Stream<'a>(&'a str);
#[derive(Clone)] struct Owned(Vec<u8>);
struct Scale<T, U>(T, U);
impl<T: Clone, U: Clone> Clone for Scale<T, U> { fn clone(&self) -> Self { Scale(self.0.clone(), self.1.clone()) } }
impl<T: Copy, U: Copy> Copy for Scale<T, U> {}
trait Interval: Clone + Copy { fn twice(&self) -> Self { self.clone() } }
struct Fake;
impl Fake { fn clone(&self) -> u8 { 1 } fn to_owned(&self) -> u8 { 1 } fn as_ref(&self) -> &Self { self } }
fn a01(span: &Span, n: usize, m: &mut u32, s: Stream<'_>, o: &Owned, t: &(u8, u16), r: &&Span) { let _ = (span.clone(), n.clone(), m.clone(), s.clone(), o.clone(), t.clone(), r.clone()); }
fn a02(span: &Span, n: usize) -> usize { let _ = (&span.clone(), span.clone().wide(), Some(n).clone()); let ref z = n.clone(); let p = (span.clone()); span.clone().end + span.clone().width() + *z + p.end }
fn a03<T: Copy>(x: Scale<T, u8>, v: &T, w: Scale<String, u8>) -> T { let _ = (x.clone(), w.clone()); v.clone() }
fn a04(f: Fake, a: [u8; 2], b: &[u8], c: &'static str, d: fn(u8) -> u8, e: *const u8, g: char) { f.clone(); a.clone(); b.clone(); c.clone(); d.clone(); e.clone(); g.clone(); (1u8).clone(); }
fn a05(v: Vec<Span>, o: Option<&Span>, m: HashMap<u8, Span>) { v[0].clone(); v.iter().map(|x| x.clone()).count(); o.unwrap().clone(); m[&1].clone(); for x in &v { x.clone(); } if let Some(x) = o { x.clone(); } Clone::clone(&v[0]); Span::clone(&v[0]); <Span as Clone>::clone(&v[0]); }
fn b01(a: Rc<u8>, b: Arc<String>, c: Weak<u8>, d: &Rc<Vec<u8>>, e: Rc<dyn Fn()>, f: Box<u8>) { a.clone(); b.clone(); c.clone(); d.clone(); e.clone(); f.clone(); Rc::clone(&a); let x: Rc<dyn std::any::Any> = a.clone(); }
fn c01(v: Vec<u8>, w: Vec<String>, o: Option<&u8>, p: Option<&String>, s: HashSet<char>) { v.iter().cloned(); w.iter().cloned(); o.cloned(); p.cloned(); s.iter().cloned(); v.iter().copied(); [Some(1)].iter().cloned(); }
fn c02(v: Vec<u8>, w: Vec<String>, o: Option<&u8>, d: VecDeque<u8>, r: &[u8]) { let a: Vec<_> = v.iter().cloned().collect(); let b: Vec<String> = w.iter().cloned().collect(); let c: VecDeque<_> = v.iter().cloned().collect(); let e: Vec<u8> = d.iter().cloned().collect(); let f: Vec<_> = r.iter().copied().collect(); let g = r[1..].iter().cloned().collect::<Vec<_>>(); }
fn d01(v: Vec<u8>, w: Vec<String>, o: Option<&String>, p: Option<u8>, n: Vec<&&u8>) { v.iter().map(|x| *x); v.iter().map(|&x| x); w.iter().map(|x| x.clone()); w.iter().map(|x| x.to_string()); o.map(|x| x.clone()); p.map(|x| x.clone()); n.iter().map(|x| **x); w.iter().map(String::clone); w.iter().map(Clone::clone); v.iter().map(|x| { *x }); }
fn d02(v: Vec<Box<u8>>, m: &mut [u8], c: Vec<(u8, u8)>, z: Vec<Option<&u8>>, s: &str) { v.iter().map(|x| **x); m.iter_mut().map(|x| *x); c.iter().map(|x| x.0); c.iter().map(|&(a, b)| (a, b)); z[0].map(|x| *x); z.into_iter().map(|x| x.map(|y| *y)); s.chars().map(|c| c); [1].iter().map(|x| -*x); }
fn e01(o: Option<String>, p: Option<u8>, q: &Option<String>, r: Result<String, u8>) { o.as_ref().cloned(); p.as_ref().cloned(); q.as_ref().cloned(); r.as_ref().cloned(); q.as_ref().map(|x| x.clone()); q.as_ref().map(Clone::clone); }
fn f01(s: String, t: &String, p: PathBuf, o: OsString, v: Vec<u8>, x: &&String, w: &Vec<u8>, f: Fake) { s.to_string(); t.to_string(); s.to_owned(); t.to_owned(); p.to_path_buf(); o.to_os_string(); v.to_vec(); x.to_string(); w.to_vec(); w.to_owned(); f.to_owned(); s.as_str().to_owned(); }
fn f02(a: &[u8], b: &str, c: &Path, d: &OsStr, e: Box<str>, g: [u8; 3], h: Rc<String>, i: Cow<'_, str>) { a.to_vec(); b.to_string(); c.to_path_buf(); d.to_os_string(); e.to_string(); g.to_vec(); h.to_string(); i.to_string(); i.to_owned(); i.clone(); }
fn f03(a: Cow<'static, [u8]>, b: &Cow<'_, str>, c: Cow<'_, Path>) { let x = a.to_owned(); let y: Cow<'_, str> = b.to_owned(); let z: Cow<'_, Path> = c.to_owned(); a.into_owned(); b.clone().into_owned(); }
fn g01(a: &&str, b: &&String, c: &&&str, d: &str, e: &&u8, f: &&Cow<'_, str>) { a.to_string(); b.to_string(); c.to_string(); d.to_string(); e.to_string(); f.to_string(); (*a).to_string(); }
fn h01(s: String, v: Vec<u8>, p: &Path, a: &str, b: Box<u8>, f: Fake) { let _: &str = s.as_ref(); let _: &str = a.as_ref(); let _: &[u8] = v.as_ref(); let _: &Path = p.as_ref(); let _: &u8 = b.as_ref(); let _: &Path = a.as_ref(); f.as_ref(); takes(a.as_ref()); }
fn h02(mut v: &mut [u8], o: Option<String>, r: Rc<u8>) { let _: &mut [u8] = v.as_mut(); o.as_ref().map(|x| x.clone()); o.as_ref().map(String::clone); o.as_ref().map(|x| x.len()); let _: &u8 = r.as_ref(); }
fn takes(_: &str) {}
fn text(_: impl AsRef<str>) {}
fn slice(_: &[u8]) {}
fn into(_: impl Into<String>) {}
fn i01(s: &str, v: &[u8], c: Cow<'_, str>, p: &Path) { takes(&s.to_string()); takes(&s.to_owned()); text(s.to_string()); slice(&v.to_vec()); into(s.to_string()); takes(&c.to_string()); takes(&c.into_owned()); Path::new(&p.to_path_buf()); }
fn i02(v: &[String], w: Vec<u8>, m: &HashMap<String, u8>, s: &str) { for x in v.to_vec() { takes(&x); } for x in w.to_vec().iter() {} m.get(&s.to_string()); v.contains(&s.to_string()); s.to_string().len(); w.to_vec().iter().count(); let _ = s.to_string() == "a"; }
fn j01(v: Vec<String>, w: Vec<u8>) { v.iter().cloned().count(); v.iter().cloned().filter(|x| x.is_empty()).count(); v.iter().cloned().map(|x| x.len()).count(); v.iter().cloned().next(); v.iter().cloned().last(); w.iter().cloned().count(); v.iter().cloned().any(|x| x.is_empty()); v.iter().cloned().skip(1); v.iter().cloned().find(|x| x.is_empty()); }
