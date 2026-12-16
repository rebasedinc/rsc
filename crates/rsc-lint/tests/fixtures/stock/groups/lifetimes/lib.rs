#![allow(unused)]
fn identity<'a>(input:&'a str)->&'a str { input }
fn borrow<'a>(input:&'a str) { let _=input; }
fn plain(input:&str)->&str{input}
fn unused<'a>(num:u8){}
fn generic<T>(num:u8){}
fn used<T>(num:T){}
fn bounds<T:Copy>(v:T) where T:Send, T:Sync {}
fn free<T:Copy + ?Sized>(v:&T){}
fn simpler<T:Copy>(v:T) {}
fn sequence()->impl Iterator<Item=u8> + ExactSizeIterator { [1,2].into_iter() }
struct Pair<A,B>(A,B);
impl<B,A> Pair<B,A>{fn other(&self){}}
struct Holder;
impl Holder { fn label(&self)->&str { "fixed" } fn good(&self)->&'static str{ "fixed" } }
type View<'a>=&'a u8;
fn names<'a,'b>(first:View<'a>,other:&'b u8){}
fn required<'a>(first:View<'a>,other:&'a u8){}
fn bound<T:Clone+Clone+Copy>(a:T){let _=a;}
fn extra<T>(value:u8)->u8 {value}
