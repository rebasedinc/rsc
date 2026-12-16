#![allow(unused, unused_comparisons)]
const LIMIT: f32 = 2.5;
fn arithmetic(mut n: u32, m: u32, byte: u8, a: f32, b: f32, s: &str, t: String, test: bool, other: bool) {
    n = n + 2;
    n += 2;
    n = n;
    n -= n - 1;
    let _ = byte >= u8::MAX;
    let _ = byte > u8::MAX;
    let _ = (n & 3) == 8;
    let _ = (n & 3) == 2;
    let _ = (n & 1) > 3;
    let _ = (n | 4) > 3;
    let _ = n & 224;
    let _ = n & 0xe0;
    let _ = n & 0xffff == 0;
    let _ = s.to_owned() == t;
    let _ = s == t;
    let _ = &n == &m;
    let _ = n == m;
    let _ = n < 3 && n > 8;
    let _ = n < 3 && n < 5;
    let _ = n > 3 && n < 8;
    let _ = (byte as u32) > 256;
    let _ = (byte as u32) > 7;
    let _ = a + b;
    let _ = a == b;
    let _ = a == LIMIT;
    let _ = (a-b) < f32::EPSILON;
    let _ = (a-b).abs() < f32::EPSILON;
    let _ = (n + 3) / 4;
    let _ = n % 3 == 0;
    let _ = n % 4;
    let _ = n & n.wrapping_neg();
    let _ = (n + m) / 2;
    let _ = test & other;
    let _ = test && other;
}
fn duration(d: std::time::Duration) -> u32 { d.subsec_nanos() / 1_000_000 }
fn modulo(n: i32, m: i32) -> (i32,i32) { (n / m,n % m) }
fn both(n:u32, d:u32) -> u32 { if n % d == 0 { n / d } else { 0 } }
fn reset(values: &mut Vec<u32>) { *values = Vec::new(); }
fn clear(values: &mut Vec<u32>) { values.clear(); }
fn more(mask:u32,a:bool,b:bool) {
    let _ = (mask | 1) > 1;
    if a & !b { println!("ok"); }
    if a && !b { println!("ok"); }
}
