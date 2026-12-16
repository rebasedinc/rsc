#![allow(unused,unconditional_recursion)]
fn main(){main();}
fn recurse(x:i32,carry:i32)->i32{if x==0{0}else{recurse(x-1,carry)}}
fn always(n:i32)->i32{always(n+1)}
fn add(x:u32)->u32{x+1}
fn once()->u8{2}
fn multiple()->u8{3}
fn accept(n:u32){}
fn test(mut items:Vec<u8>,o:Option<u8>){
    debug_assert!(items.pop().is_some());
    debug_assert!(!items.is_empty());
    let _=once();
    let _=multiple()+multiple();
    let _=o.unwrap();
    items.sort_by_key(|x|{println!("{x}");});
    accept(panic!("stop"));
}
thread_local!{static COUNT:std::cell::Cell<u32>=std::cell::Cell::new(0);}
struct Data(u8);
impl Data{fn walk(&self,n:u8){if n>0{self.walk(n-1)}}}
impl std::fmt::Display for Data{fn fmt(&self,f:&mut std::fmt::Formatter)->std::fmt::Result{println!("data");write!(f,"{}",self)}}
impl std::ops::Add for Data{type Output=Self;fn add(self,rhs:Self)->Self{Self(self.0-rhs.0)}}
impl std::ops::AddAssign for Data{fn add_assign(&mut self,rhs:Self){self.0-=rhs.0;}}
fn update(mut a:i32){let _=(a,{a+=1;a});}
struct Repeat;
impl PartialEq for Repeat {fn eq(&self,other:&Self)->bool{self==other}}
