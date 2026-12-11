#![allow(dead_code, unused_variables)]
#[cfg_attr(all(unix, target_pointer_width = "64"), allow(unused))]
#[derive(Clone, Debug)]
struct Data;
#[repr(C, align(8))]
struct Aligned(u8);
#[doc = r#"left,  right = unchanged"#]
fn described() {}
#[macro_export]
#[allow_internal_unstable(stdsimd_internal, stdsimd)]
macro_rules! preserved {
    ($name:ident) => {
        $name
    };
}
#[tool::custom(a+-b,('a),literal="a, b",inner::META)]
fn external() {}
#[cfg(all(
    not(feature = "libm"),
    not(feature = "std"),
    not(feature = "nostd-libm")
))]
fn portable() {}
#[cfg_attr(
    all(unix, target_pointer_width = "64"),
    allow(long_setting_a, long_setting_b, long_setting_c, long_setting_d)
)]
fn conditional() {}
#[allow(
    first_large_setting,
    second_large_setting,
    third_large_setting,
    fourth_large_setting
)]
fn large() {}
#[unsafe(export_name = "[callback][async-lift]local:local/backpressure#inc-then-later-dec-backpressure")]
fn exported() {}
