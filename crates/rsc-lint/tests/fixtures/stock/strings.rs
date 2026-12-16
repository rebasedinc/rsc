#![allow(unused)]
fn text(mut s:String,x:&str,y:&str,n:u32) {
    s = s + x;
    s += x;
    let _ = s.clone() + y;
    let _ = "".to_string();
    let _ = String::from("");
    let _ = String::new();
    let _ = x.to_lowercase() == y.to_lowercase();
    let _ = x.to_ascii_lowercase() == y.to_ascii_lowercase();
    let _ = x == y;
    let _ = "number {n}";
    let _ = "number";
    let _ = concat!("only");
    let _ = concat!("one","two");
    s.push_str(&format!("{}",n));
    s.push_str(x);
}
fn view(_: &str) {}
fn empty(){ view(&String::new()); view(""); }
