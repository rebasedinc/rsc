#![allow(unused)]
mod flat;
mod tree;
mod other;
#[path="flat.rs"] mod alias;
#[macro_export]
macro_rules! call {()=>{crate::run()}}
pub fn run(){print!("hello");}
const BIG:&str=include_str!("text.txt");
const SMALL:&str=include_str!("tiny.txt");
enum Ordering{Zulu,Alpha}
enum Sorted{Alpha,Zulu}
#[test]
fn test_example(){}
#[cfg(test)]
mod tests{#[test] fn good(){}}
fn after(){}
