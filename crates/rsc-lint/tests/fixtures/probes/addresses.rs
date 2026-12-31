//! Compare inferred and explicit destinations. A constructor and an ordinary call have different types.
#![warn(clippy::as_conversions, clippy::as_underscore, clippy::as_pointer_underscore, clippy::as_ptr_cast_mut)]
#![warn(clippy::cast_enum_constructor, clippy::cast_enum_truncation, clippy::cast_nan_to_int)]
#![warn(clippy::confusing_method_to_numeric_cast, clippy::manual_dangling_ptr, clippy::needless_type_cast)]
#![allow(function_casts_as_integer)]
pub enum Value { Byte(u8) }
#[repr(u16)]
pub enum Code { Low = 255, High = 256 }
pub fn convert(n: u8, bytes: &[u8]) {
    let a: u8 = 10;
    let _ = a as i32 + 5;
    let _ = a as i32 * 2;
    let _: u32 = n as _;
    let _: *const u8 = bytes.as_ptr() as *const _;
    let _ = bytes.as_ptr() as *mut u8;
    let _ = 1usize as *const u8;
    let _ = Value::Byte as usize;
    let _ = Code::High as u8;
    let _ = Code::Low as u16;
    let _ = f32::NAN as i32;
    let _ = u16::max as usize;
    let _ = u16::max(1, 2) as usize;
}
