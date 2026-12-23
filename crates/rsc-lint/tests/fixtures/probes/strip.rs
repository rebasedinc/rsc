//! A slice behind `starts_with` or `ends_with`.
#![warn(clippy::manual_strip)]
#![allow(unused)]
use std::borrow::Cow;
use std::rc::Rc;
fn a01(s: &str) -> usize { if s.starts_with("ab") { let rest = &s[2..]; return rest.len(); } 0 }
fn a02(s: &str) -> usize { if (s.starts_with("ab")) { let rest = (&s[2..]); return rest.len(); } 0 }
fn a03(s: &str) -> usize { if s.starts_with("ab") { let rest: &str = &s[2..]; return rest.len(); } 0 }
fn a04(s: String) -> usize { if s.starts_with("ab") { let rest = &s[2..]; return rest.len(); } 0 }
fn a05(s: String) -> usize { if s.ends_with("ab") { let rest = &s[..s.len() - 2]; return rest.len(); } 0 }
fn a06(s: &str) -> usize { if s.ends_with("ab") { let rest = &s[..s.len() - 2]; return rest.len(); } 0 }
fn a07(s: &str) -> usize { if s.starts_with('é') { let rest = &s[2..]; return rest.len(); } 0 }
fn a08(s: &str) -> usize { if s.starts_with('\n') { let rest = &s[1..]; return rest.len(); } 0 }
fn a09(s: &str) -> usize { if s.starts_with("\n") { let rest = &s[2..]; return rest.len(); } 0 }
fn a10(s: &str) -> usize { if s.starts_with('"') { let rest = &s[1..]; return rest.len(); } 0 }
fn a11(s: &str) -> usize { if s.starts_with('\'') { let rest = &s[1..]; return rest.len(); } 0 }
fn a12(s: &str) -> usize { if s.starts_with(r"\a") { let rest = &s[2..]; return rest.len(); } 0 }
fn a13(s: &str) -> usize { if s.starts_with(r#"a""#) { let rest = &s[2..]; return rest.len(); } 0 }
fn a14(s: Cow<'_, str>) -> usize { if s.starts_with("ab") { let rest = &s[2..]; return rest.len(); } 0 }
fn a15(s: Rc<str>) -> usize { if s.ends_with("ab") { let rest = &s[..s.len() - 2]; return rest.len(); } 0 }
fn a16(s: Box<str>) -> usize { if s.ends_with("ab") { let rest = &s[..s.len() - 2]; return rest.len(); } 0 }
fn a17(s: &String) -> usize { if s.ends_with("ab") { let rest = &s[..s.len() - 2]; return rest.len(); } 0 }
fn a18(s: &str, p: &str) -> usize { if s.starts_with(p) { let rest = &s[p.len()..]; return rest.len(); } 0 }
fn a19(s: &str, p: &String) -> usize { if s.starts_with(p) { let rest = &s[p.len()..]; return rest.len(); } 0 }
fn a20(s: &str, p: char) -> usize { if s.starts_with(p) { let rest = &s[p.len_utf8()..]; return rest.len(); } 0 }
fn a21(s: &str) -> usize { if s.starts_with("ab") { let mut rest = &s[2..]; rest = ""; return rest.len(); } 0 }
fn a22(s: &str) -> usize { let rest = "x"; if s.starts_with("ab") { let n = rest.len(); let rest = &s[2..]; return rest.len() + n; } 0 }
fn a23(mut s: String) -> usize { if s.starts_with("ab") { let rest = s[2..].to_string(); s.push('x'); return rest.len(); } 0 }
fn a24(mut s: String) -> usize { if s.starts_with("ab") { let rest = s[2..].to_string(); return rest.len() + s.trim().len(); } 0 }
fn a25(s: &mut String) -> usize { if s.starts_with("ab") { let rest = s[2..].to_string(); s.push('x'); return rest.len(); } 0 }
fn a26(s: &mut String) -> usize { if s.starts_with("ab") { let rest = s[2..].to_string(); return rest.len(); } 0 }
fn t26(s: &mut String) {}
fn a27(s: &mut String) -> usize { if s.starts_with("ab") { let rest = s[2..].to_string(); t26(s); return rest.len(); } 0 }
fn a28(s: &str) -> usize { if s.starts_with("ab") { let f = || s[2..].len(); return f(); } 0 }
fn a29(s: &str) -> usize { if s.starts_with("ab") { return s[2..][1..].len(); } 0 }
fn a30(s: &str) -> bool { if s.starts_with("ab") { return s[2..] == *"x"; } false }
fn a31(s: &str) -> bool { if s.starts_with("ab") { return &s[2..] == "x"; } false }
fn a32(s: &str) { if s.starts_with("ab") { println!("{}", &s[2..]); } }
fn a33(s: &str) { if s.starts_with("ab") { println!("{}", s[2..].len()); } }
fn a34(s: &str) { if s.starts_with("ab") { println!("{} {}", &s[2..], s[2..].len()); } }
fn a35(s: &str) { if s.starts_with("ab") { let s = &s[2..]; println!("{} {}", s, &s[2..]); } }
fn a36(s: &str) { if s.starts_with("ab") { assert_eq!(&s[2..], "x"); } }
fn a37(s: &str) { if s.starts_with("ab") { let n = &s[3..]; println!("{n}"); } }
fn a38(s: &str) { if s.starts_with("ab") { let n = &s[..2]; println!("{n}"); } }
fn a39(s: &str) { if s.starts_with("ab") { let n = &s[2..4]; println!("{n}"); } }
fn a40(s: &str) { if s.len() == 1 { } else if s.starts_with("ab") { let n = &s[2..]; println!("{n}"); } else if s.starts_with("c") { println!("{}", &s[1..]); } }
fn a41(s: &str) { if s.starts_with("ab") && s.len() > 3 { let n = &s[2..]; println!("{n}"); } }
fn a42(s: &str) { if s.starts_with("ab") { if s.len() > 3 { let n = &s[2..]; println!("{n}"); } } }
fn a43(s: &str) { if s.starts_with("ab") { if s.len() > 3 { let n = &s[2..]; println!("{n}"); } else { let n = &s[2..]; println!("{n}"); } } }
const P: &str = "ab";
fn a44(s: &str) { if s.starts_with(P) { let n = &s[P.len()..]; println!("{n}"); } }
fn a45(s: &str) { if s.starts_with(P) { let n = &s[2..]; println!("{n}"); } }
fn a46(s: &str) { if P.starts_with(s) { let n = &P[s.len()..]; println!("{n}"); } }
struct A { s: String }
impl A { const S: &'static str = "abc"; fn b01(&self) { if self.s.starts_with("ab") { let n = &self.s[2..]; println!("{n}"); } }
fn b02(&self) { if Self::S.starts_with("ab") { let n = &Self::S[2..]; println!("{n}"); } } }
fn a47(s: &str) { if s.starts_with("ab") { let n = &s[0x2..]; println!("{n}"); } }
fn a48(s: &str) { if s.starts_with("ab") { let n = &s[2usize..]; println!("{n}"); } }
fn a49(s: &str) { if s.starts_with("ab") { let n = &s[(2)..]; println!("{n}"); } }
fn a50(s: &str) { if s.starts_with("ab") { let n = &s["ab".len()..]; println!("{n}"); } }
fn a51(s: &str) { if s.starts_with("ab") { let n = &s["cd".len()..]; println!("{n}"); } }
fn a52(s: &str) { if s.starts_with(&"ab".to_string()) { let n = &s[2..]; println!("{n}"); } }
fn a53(s: &str) { if s.starts_with(|c: char| c == 'a') { let n = &s[1..]; println!("{n}"); } }
fn a54(s: &str) { if s.starts_with(['a', 'b']) { let n = &s[1..]; println!("{n}"); } }
fn a55(s: &str) { if s.starts_with("ab") { let n = &s[2..].trim(); println!("{n}"); } }
fn a56(s: &str) { if s.starts_with("ab") { let n = s[2..].parse::<u8>(); println!("{n:?}"); } }
fn a57(s: &str) { if s.starts_with("ab") { fn g(s: &str) -> &str { &s[2..] } println!("{}", g(s)); } }
fn a58(s: &str) { if s.starts_with("") { let n = &s[0..]; println!("{n}"); } }
fn a59(s: &str) -> Option<&str> { if s.starts_with("ab") { Some(&s[2..]) } else { None } }
fn a60(s: &str) -> &str { if s.starts_with("ab") { &s[2..] } else { s } }
fn a61<'a>(s: &'a str, stripped: &str) -> &'a str { if s.starts_with("ab") { &s[2..] } else { s } }
fn a62(s: &str) -> &str { if !s.starts_with("ab") { s } else { &s[2..] } }
fn a63(s: &str) -> &str { let s = s; if s.ends_with('/') { &s[..s.len() - 1] } else { s } }
fn a64(s: &str) -> &str { let s = s; if s.ends_with('/') { &s[..(s.len() - 1)] } else { s } }
fn a65(s: &[u8]) -> &[u8] { if s.starts_with(b"ab") { &s[2..] } else { s } }
fn a66(s: &str) -> String { if s.starts_with("ab") { format!("{}{}", &s[2..], s) } else { s.to_string() } }
fn a67(s: &str) -> String { if s.starts_with("ab") { format!("{}{}", s[2..].to_owned(), s) } else { s.to_string() } }
fn a68(s: &str) { if s.starts_with("ab") { #[allow(unused)] let n = &s[2..]; } }
fn a69(s: &str) { if s.starts_with("ab") { assert!(&s[2..] == "x"); assert!(s[2..].is_empty()); } }
fn a70(s: &str) { if s.starts_with("ab") { println!("{}", &s[2..] == "x"); } }
fn a71(s: &str) { if s.starts_with("ab") { println!("{}", s[2..].len() == 1); } }
fn a72(s: &str) -> bool { if s.starts_with("ab") { &s[2..] < "x" } else { false } }
fn a73(s: &str) -> bool { if s.starts_with("ab") { "x" == &s[2..] } else { false } }
fn a74(s: &str) -> bool { if s.starts_with("ab") { (&s[2..]).len() == 2 } else { false } }
fn a75(s: &str) -> String { if s.starts_with("ab") { String::new() + &s[2..] } else { String::new() } }
fn a76(s: &str) -> usize { if s.starts_with("ab") { match &s[2..] { "x" => 1, _ => 2 } } else { 0 } }
fn a77(s: &str) -> bool { if s.starts_with("ab") { matches!(&s[2..], "x" | "y") } else { false } }
fn a78(s: &str) -> Vec<&str> { if s.starts_with("ab") { vec![&s[2..]] } else { vec![] } }
fn a79(s: &str) -> usize { if s.starts_with("ab") { let n = async { s[2..].len() }; 1 } else { 0 } }
fn a80(s: &str) -> usize { while s.starts_with("ab") { return s[2..].len(); } 0 }
fn a81(s: &str) -> usize { if s.starts_with("ab") { for c in s[2..].chars() { if c == 'x' { return 1; } } } 0 }
