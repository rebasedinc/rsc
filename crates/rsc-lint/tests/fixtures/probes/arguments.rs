//! Expressions in the arguments of the standard macros. The driver reads the arguments as other expressions. It skips a
//! macro call that is a direct argument, because the node around that call is a part of the outer macro.
#![warn(clippy::assertions_on_result_states, clippy::bool_comparison, clippy::char_lit_as_u8)]
#![warn(clippy::clone_on_copy, clippy::collapsible_if, clippy::comparison_to_empty, clippy::double_parens)]
#![warn(clippy::eq_op, clippy::excessive_precision, clippy::expect_fun_call, clippy::explicit_auto_deref)]
#![warn(clippy::format_collect, clippy::format_in_format_args, clippy::identity_op, clippy::int_plus_one)]
#![warn(clippy::iter_nth_zero, clippy::len_zero, clippy::let_and_return, clippy::let_unit_value)]
#![warn(clippy::manual_range_contains, clippy::map_clone, clippy::match_like_matches_macro)]
#![warn(clippy::needless_bool, clippy::needless_borrow, clippy::needless_return, clippy::nonminimal_bool)]
#![warn(clippy::nonstandard_macro_braces)]
#![warn(clippy::op_ref, clippy::or_fun_call, clippy::precedence, clippy::print_with_newline)]
#![warn(clippy::question_mark, clippy::rc_clone_in_vec_init, clippy::redundant_closure)]
#![warn(clippy::redundant_field_names, clippy::redundant_pattern_matching, clippy::single_range_in_vec_init)]
#![warn(clippy::to_string_in_format_args, clippy::uninlined_format_args, clippy::unit_arg)]
#![warn(clippy::unnecessary_cast, clippy::unnecessary_fold, clippy::unused_unit, clippy::unwrap_used)]
#![warn(clippy::useless_conversion, clippy::zero_ptr)]
#![allow(unused)]
use std::{fmt::Write as _, rc::Rc};
struct P { x: u8 }
fn unit() {}
fn a01(a: &str) { let v = vec![format!("{}", a)]; let v = vec![(format!("{}", a))]; let v = vec![format!("{}", a).len()]; }
fn a02(a: &str) { assert!(format!("a {}", a) == "a"); assert_eq!(format!("a {}", a), "a"); assert_eq!(format!("a {}", a).len(), 1); }
fn a03(a: &str) { println!("{}", format!("{}", a)); println!("{x}", x = format!("{}", a)); println!("{}", &format!("{}", a)); }
fn a04(a: &str) { let v = vec![format!("a")]; let v = vec![format!("a").len()]; dbg!(format!("a {}", a)); }
fn a05(a: &str) { let v = vec![{ println!("{}", a); 1 }]; assert!({ println!("{}", a); true }); dbg!({ println!("\n"); }); }
fn a06(a: u8) { let v = vec![vec![Rc::new(a); 2]]; let v = vec![(vec![Rc::new(a); 2], 1)]; let v = vec![[0..200]]; let v = vec![vec![0..200]]; }
fn a07(a: u8) -> Vec<u8> { vec![todo!()] }
fn a08(a: u8) -> Vec<u8> { vec![unimplemented!("a"), unreachable!(), panic!("a {}", a)] }
fn a09(a: u8) { let v = vec![dbg!(a), dbg!(a).count_ones() as u8]; println!("{}", dbg!(a)); }
fn a10(a: bool) { let v = vec![assert!(a), assert!(true)]; let v = vec![(assert_eq!(a, true), 1)]; }
fn a11(a: Result<u8, u8>) { let v = vec![assert!(a.is_ok())]; dbg!(assert!(a.is_ok())); }
fn a12(a: &[u8]) { let v = vec![a.iter().map(|x| format!("{x}")).collect::<String>()]; }
fn a13(a: Option<u8>, s: &str) { println!("{}", a.expect(&format!("a {}", s))); let v = vec![a.expect(&format!("a {s}"))]; }
fn a14(s: &str) -> String { let mut t = String::new(); assert!(write!(t, "{}", "a").is_ok()); let v = vec![write!(t, "{}", "a")]; t }
fn a15(s: &str) { let v = vec![print!("a\n")]; let v = vec![println!("")]; println!("{:?}", print!("{}", "a")); }
fn b01(a: u8, b: u8) { assert!(a == a); assert!((a == b) == true); assert!(a >= 1 && a < 4); assert!(!(a == b)); println!("{}", a + 0); }
fn b02(a: &[u8], s: &str) { assert!(a.len() == 0); assert!(s == ""); assert_eq!(a.len() == 0, s.len() > 0); println!("{}", a.len() != 0); }
fn b03(a: u8, b: i32) { println!("{} {}", a.clone(), a as u8); assert_eq!(a.clone(), b as i32 as u8); let v = vec![a.clone(), 'a' as u8, u8::from(a)]; }
fn b04(a: &u8, b: &u8) { assert!(&*a == &*b); assert!(&a == &b); assert_eq!(&a, &b); println!("{}", (&a).count_ones()); }
fn b05(a: &[u8]) { println!("{:?}", a.iter().nth(0)); println!("{:?}", a.iter().map(|x| *x).max()); println!("{}", a.iter().fold(0, |t, x| t + x)); }
fn b06(a: Option<u8>) { println!("{:?}", a.map(|x| u8::from(x))); println!("{:?}", a.map(|x| { return x; })); println!("{}", a.unwrap()); }
fn b07(a: Option<u8>) { println!("{:?}", if let Some(_) = a { 1 } else { 2 }); assert!(match a { Some(_) => true, _ => false }); assert!(if a.is_some() { true } else { false }); }
fn b08(a: Option<u8>) -> Option<u8> { println!("{}", if a.is_none() { return None } else { 1 }); println!("{}", { let x = 1; x }); None }
fn b09(a: u8, b: u8) { println!("{}", 1 << 2 + a); println!("{}", a & b == 0 || true); println!("{}", a >= b + 1); println!("{}", 1.234_567_89_f32); }
fn b10(x: u8) { println!("{}", P { x: x }.x); println!("{:?}", (1)); println!("{:?}", ((1, 2))); assert!((x == 1)); assert!(((x == 1))); }
fn b11(a: bool, b: bool) { println!("{:?}", { if a { if b { unit(); } } }); println!("{:?}", unit()); println!("{:?}", Some(unit())); let v = vec![unit()]; }
fn b12(a: &u8) { println!("{:?}", 0 as *const u8); println!("{}", a.to_string()); println!("{}", a.to_string().len()); println!("{:?}", { let x = unit(); 1 }); }
fn b13(a: Option<String>) { println!("{}", a.unwrap_or(String::new())); println!("{}", (|x: u8| -> () { unit() })(1) == ()); println!("{}", vec![1, 2].len()); }
fn b14(a: String) { println!("{}", String::from(a.clone())); println!("{}", &a.len()); println!("{}", format!("a {}", a)); }
fn c01(a: u8, b: u8) { assert!(matches!(a, 1) == true); assert!(!matches!(a, 1 | 2)); assert!(matches!(a.clone(), 1)); assert!(matches!(&a, 1) && a == a); }
fn c02(a: &str) { panic!("{}", a); panic!("{}", format!("{}", a)); panic!("{}", a.to_string()); assert!(a == a, "{}", a.to_string()); }
fn c03(a: Option<u8>) { debug_assert!(a.map(|x| x) == a); debug_assert_eq!(a.clone(), None); debug_assert!(a.is_some() == true, "{:?}", a.clone()); }
fn c04(a: &str) { eprintln!("{}", { let b = a.len() + 0; b }); write!(String::new(), "{}", a.len() == 0); writeln!(String::new(), "{}", a.clone()); }
fn c05(a: &str) { assert_ne!(a, format! {"{a}x"}); let v = vec! {1, 2}; let v = vec![vec! {1, 2}]; println! {"{}", vec!(1).len()}; dbg!(vec!(1, 2)); }
fn take(v: &[u8]) {}
unsafe fn c06(p: *const [u8], q: &Vec<u8>, r: &&Vec<u8>) { (&(*p)).len(); (&*p).len(); (&(*q)).len(); (&*q).len(); take(&(*q)); take(&*q); take(&(*(q))); take(&(**r)); take(&(*(*r))); }
trait Take { fn get(&mut self) -> u8; }
impl Take for &[u8] { fn get(&mut self) -> u8 { 1 } }
fn c07(mut a: &[u8]) { (&mut a).get(); (&a).get(0); }
trait Stop { fn shutdown(&self); fn halt(&self); }
impl Stop for std::net::TcpStream {
    fn shutdown(&self) { let _ = std::net::TcpStream::shutdown(self, std::net::Shutdown::Both); let a = Stop::halt(self); }
    fn halt(&self) { let a = std::net::TcpStream::halt(self); let b = self.shutdown(std::net::Shutdown::Both); let c = self.halt(); }
}
