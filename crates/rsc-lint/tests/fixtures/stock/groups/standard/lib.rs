#![feature(rustc_private)]
#![allow(unused)]
extern crate once_cell;
use std::io::{Read,Write};
use std::time::{Instant,Duration};
static CACHE:once_cell::sync::Lazy<String>=once_cell::sync::Lazy::new(String::new);
fn text(s:&str,c:char){
    let _=matches!(c,'a'..='z');
    let _=s.trim_matches(|ch|ch=='a'||ch=='b');
    if s.starts_with("pre"){let _=&s[3..];}
    let _=std::path::MAIN_SEPARATOR.to_string();
    let mut path=std::path::PathBuf::new();
    path.push("dir");
}
fn times(then:Instant){
    let _=Instant::now()-then;
    let _=then-Duration::from_secs(1);
    let _=Duration::from_secs(60);
    let _=Duration::from_secs(11);
}
fn files(mut file:std::fs::File,mut p:std::fs::Permissions){
    use std::os::unix::fs::PermissionsExt;
    p.set_mode(644);
    p.set_mode(0o644);
    p.set_readonly(false);
    let _=std::io::BufReader::new(std::io::stdin());
    let _=std::fs::OpenOptions::new().write(true).append(true).open("data");
    let mut bytes=Vec::with_capacity(32);
    file.read(&mut bytes).unwrap();
    file.write(b"test").unwrap();
    file.write_all(b"test").unwrap();
    writeln!(std::io::stdout(),"hi").unwrap();
    std::process::Command::new("example").spawn().unwrap();
}
fn replace(s:&mut String){let _=std::mem::replace(s,String::default());}
fn other(text:&str,mut flag:bool){
    let _=Duration::from_secs(6000);
    let _: &str=&std::path::MAIN_SEPARATOR.to_string();
    let _=if flag{flag=false;true}else{false};
}
fn permissions(){
    use std::os::unix::fs::PermissionsExt;
    let _=std::fs::Permissions::from_mode(755);
}
