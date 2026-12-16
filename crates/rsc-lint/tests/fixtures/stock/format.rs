#![allow(unused)]
fn print(s: &str, n: usize, p:*const u8) {
    let _ = format!("id: {}",format!("{}", n));
    let _ = format!("id: {}",n.to_string());
    let _ = format!("id: {}",n);
    let _ = format!("ptr: {:p}",p);
    let _ = format!("id: {:?}",n);
    let _ = format!("id: {}", n,);
    let _ = format!("id: {:>5}",format_args!("{}", n));
    let _ = format!("id: {}",&n);
    let _ = format!("text: {}",s);
}
fn path(p:&std::path::Path) {
    println!("{:?}",p);
    println!("{}",p.display());
}
