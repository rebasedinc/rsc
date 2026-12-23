#![allow(unused,unconditional_panic)]
fn numbers(mut n:u32, m:u32, a:f32, s:i32) {
    let _ = 3.14159f64;
    let _ = 3.141f64;
    let _ = 1.123456789f32;
    let _ = 1.125f32;
    let _ = std::mem::size_of::<u32>() * 8;
    let _ = 8 * std::mem::size_of::<u16>();
    let _ = std::mem::size_of::<u32>() * 4;
    let _ = 32 - n.leading_zeros();
    let _ = n.leading_zeros();
    let _ = if n > m { n - m } else { m - n };
    let _ = if n > m { n - m } else { 0 };
    let _ = n.count_ones() == 1;
    let _ = n.count_ones() == 2;
    let _ = (n << 8) | (n >> 24);
    let _ = (n << 8) | (n >> 16);
    let _ = n.max(2).min(9);
    let _ = n.max(8).min(2);
    let _ = a != f32::INFINITY && a != f32::NEG_INFINITY && !a.is_nan();
    let _ = a == f32::INFINITY || a == f32::NEG_INFINITY;
    let _ = a == f32::INFINITY;
    let _ = ((s % 5) + 5) % 5;
    let _ = s % 5;
    let _ = n >= 3 && n < 9;
    let _ = n >= 3 && m < 9;
    let _ = 0.0f32 / 0.0;
    let _ = 1.0f32 / 0.0;
    let _ = s * -1;
    let _ = s * -2;
    let _ = 2 ^ 8;
    let _ = 5 ^ 8;
    if n < u32::MAX { n += 1; }
    if n > 0 { n -= 1; }
    if n > 3 { n -= 1; }
}
fn bits(n:u32)->u32 { u32::BITS - n.leading_zeros() }
fn size()->usize { std::mem::size_of::<i16>() * 8 }
fn width()->usize { std::mem::size_of::<i16>() * 4 }
use std::mem::size_of;
fn plain()->usize { size_of::<u32>() * 8 }
fn bytes()->usize { size_of::<u32>() * 4 }
fn backwards(a:u32,b:u32)->u32 { if a > b { b - a } else { 0 } }
