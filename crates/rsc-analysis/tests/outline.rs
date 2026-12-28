//! The bodies that the outline of a file leaves out. `«` and `»` mark each one, written by hand.

use rsc_analysis::{Source, outline};
use rsc_resolve::{Input, expand::Expanded};
use rsc_syntax::Edition;

/// A host keeps the findings of the other files after an edit in a body that the outline leaves out. An edit of another
/// body can add an item, an impl, a macro or an undecided part to the crate, so the outline must hold it.
#[test]
fn the_outline_holds_each_body_that_another_file_can_see() {
    let marked = r#"
const SIZE: usize = { 1 };
static CALL: fn() -> u8 = || { 1 };
macro_rules! adds { () => { impl Clone for Unit { fn clone(&self) -> Self { Unit } } } }
macro_rules! gives { ($($t:tt)*) => { $($t)* } }
macro_rules! block { () => {{ const LOCAL: u8 = 1; LOCAL }} }
struct Unit;
fn plain<const N: usize>() -> impl Fn() -> u8 where [u8; N]: Copy {« let x = 1; move || { x } »}
fn empty() {«»}
impl Unit { fn method(&self) {« gives!(1); #[cfg(off)] let x = 1; »} }
trait Unknown { fn required(&self); fn provided(&self) {« self.required() »} }
mod inline { fn inner() {« »} }
fn outer() { let x = 1; fn nested() {« »} { impl Unit { fn local() {« »} } } }
fn imports() { use std::fmt; }
fn expands() { adds!(); }
fn includes() { include!("block.rs"); }
fn captures() { gives! { fn given() {} } }
fn constant() -> u8 { block!() }
fn undecided() { #[cfg(open)] let x = 1; }
fn passes() { gives! { #[cfg(open)] let x = 1; } }
#[unknown] fn rewritten() { 1; }
#[unknown] mod whole { fn below() { 1; } }
impl Unit { #[inline] fn known() {« »} #[unknown::path] fn member() { 1; } }
gives! { fn generated() { 1; } }
cfg_if::cfg_if! { if #[cfg(all())] { fn chosen() { 1; } } }
"#;
    let (mut source, mut shown, mut bodies) = (String::new(), String::new(), Vec::new());
    for part in marked.split('»') {
        let (before, body) = part.split_once('«').unwrap_or((part, ""));
        source += before;
        shown += before;
        if part.contains('«') {
            bodies.push(source.len()..source.len() + body.len());
            source += body;
        }
    }
    let input = Input {
        edition: Edition::E2024,
        crates: &["cfg_if"],
        cfg: &|name, _| (name != "open").then_some(false),
    };
    let hidden = |source: &str| {
        let load = |path: &str| match path {
            "lib.rs" => Some(source.as_bytes()),
            "block.rs" => Some(&b"{ impl Copy for Unit {} }"[..]),
            _ => None,
        };
        let expanded = Expanded::read("case", "lib.rs", input, &|_| None, load, || false).expect("a crate");
        let code = expanded.facts();
        let facts = expanded.written(&code);
        Source::new(&code)
            .bodies(&facts)
            .remove("lib.rs")
            .expect("the root file")
    };
    assert_eq!(hidden(&source), bodies);
    assert_eq!(outline(source.as_bytes(), &bodies), shown.as_bytes());
    // The last brace closes the block of the `if`, so the function has no end.
    assert_eq!(hidden("fn whole() { 1; } fn open() { if true { 1; }"), []);
}
