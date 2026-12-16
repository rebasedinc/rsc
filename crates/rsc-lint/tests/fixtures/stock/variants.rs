#![allow(unused)]

fn load() -> u32 { 8 }
fn note(x: u32) {}

fn variants(a: Option<u32>, b: Option<u32>, r: Result<u32, u8>, s: Option<String>, text: Option<&str>, flag: bool) {
    let _ = a.and_then(|x| Some(x + 1));
    let _ = a.and_then(|x| x.checked_add(1));
    let _ = a.map(|x| x.checked_add(1)).flatten();
    let _ = a.map(|x| x + 1).unwrap_or(3);
    let _ = a.map(|x| x > 1).unwrap_or(false);
    let _ = a.map_or(false, |x| x > 1);
    let _ = a.map_or(9, |x| x + 1);
    let _ = a.map_or(Err("bad"), |x| Ok(x));
    let _ = a.ok_or("bad");
    let _ = a.and_then(|x| b.map(|y| (x, y)));
    let _ = a.zip(b);
    let _ = a.zip(None::<u8>);
    let _ = a.map_or_else(load, |x| x);
    let _ = r.map_or_else(|_| load(), |x| x);
    let _ = r.map_err(|_| "bad");
    let _ = r.map_err(|err| u32::from(err));
    let _ = a.unwrap_or(load());
    let _ = a.unwrap_or_else(|| 7);
    let _ = a.unwrap_or(8);
    let _ = s.unwrap_or(String::new());
    let _ = a.expect(&format!("missing {flag}"));
    let _ = a.expect("missing");
    let _ = Some(5u32).unwrap();
    let _ = Some(6u32).filter(|x| *x > 2);
    let _ = a.filter(|x| *x > 2);
    let _ = flag.then_some(1).unwrap_or(2);
    let _ = text.as_deref();
    let _ = text.map(|v| v.len());
    let _ = a.clone().take();
    let mut other = b;
    let _ = other.take();
    let _ = other;
    let _ = a.map(|x| { note(x); x });
    let _ = a.map(|x| { note(x); x + 1 });
}
fn borrow(s: &Option<String>) {
    let _ = s.as_ref().map(|x| x.as_str());
    let _ = s.as_deref();
}
fn tail(a: Option<u32>, b: Option<u32>) -> Option<u32> {
    a.and_then(|_| b)
}
fn more(a: Option<u32>, s: &Option<String>, flag: bool) {
    let _ = Some(9).filter(|_| flag);
    let _ = s.as_ref().map(std::ops::Deref::deref);
    let _ = a.map(|x| x > 7) == Some(true);
    let _ = a.map(|x| x > 7).unwrap_or_default();
}
fn finish(a: Option<u32>) -> Option<u32> {
    a.and_then(|x| x.checked_add(2))
}
fn deref(s: Option<String>) {
    let _ = s.as_ref().map(std::ops::Deref::deref);
    let _ = s.as_deref();
}
