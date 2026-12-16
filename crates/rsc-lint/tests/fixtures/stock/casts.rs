#![allow(unused, function_casts_as_integer, invalid_nan_comparisons, deprecated)]

fn numbers(s: i32, t: u32, b: u8, d: f64) {
    let _ = s as u32;
    let _ = t as i32;
    let _ = t as u8;
    let _ = t as f32;
    let _ = b as u16;
    let _ = d as f32;
    let _ = s as i32;
    let _: u32 = b as _;
    let _ = s.abs() as u32;
    let _ = f32::NAN as i32;
    let _ = 'A' as u8;
    let _ = 'B' as u32;
    let _ = u16::from(b);
}

fn addresses(p: *const u8, q: *const u32, r: &u8, bytes: &[u8], n: u8, wide: *const [u32]) {
    let _ = p as *const u32;
    let _ = q as *const u8;
    let _ = p as *mut u8;
    let _ = r as *const u8;
    let _ = &n as *const u8;
    let _: *const u8 = r as *const _;
    let _ = 0 as *const u8;
    let _ = bytes.as_ptr() as *mut u8;
    let _ = wide as *const [u8];
    let _ = p.cast::<u32>();
    let _ = std::ptr::from_ref(r);
    let _ = std::ptr::null::<u8>();
}

enum Data { Item(u32) }
fn item() {}
fn functions(f: fn()) {
    let _ = item as usize;
    let _ = f as u32;
    let _ = u16::max as usize;
    let _ = Data::Item as usize;
    let _ = item as fn();
    let _ = Data::Item as fn(u32) -> Data;
}

#[repr(u16)]
enum Code { Low = 255, High = 256 }
fn other(f: fn(), p: *const u8, len: usize) {
    let _ = f as u64;
    let _ = Code::Low as u8;
    let _ = Code::High as u8;
    unsafe {
        let _ = std::slice::from_raw_parts(p, len) as *const [u8];
    }
    let _ = std::ptr::slice_from_raw_parts(p, len);
    let a: u8 = 7;
    let _ = a as i32;
    let b: u8 = 8;
    let _ = b;
    let _ = b as i32;
}
