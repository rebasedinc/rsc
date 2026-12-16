#![allow(unused)]
fn output(mut w: impl std::io::Write, n: u32) {
    print!("hello\n");
    eprint!("error\n");
    println!("");
    eprintln!("");
    println!("{}", "hello");
    println!("{:?}", n);
    println!("{}", n);
    println!("{n}");
    let _ = write!(w, "line\n");
    let _ = writeln!(w, "");
    let _ = writeln!(w, "{}", "ok");
    let _ = writeln!(w, "{n}");
    let _ = dbg!(n);
    let _ = format!("constant");
    let _ = format!("value {n}");
}
fn a() { panic!("bad"); }
fn b() { todo!(); }
fn c() { unreachable!(); }
fn d() { unimplemented!(); }
fn assertions(b: bool, n: u32) {
    assert!(b);
    assert!(b, "message");
    assert!(true);
    assert_eq!(b, true);
    assert_eq!(b, false, "false");
    assert!(n == 1);
    assert_eq!(n, 1, "one");
}

fn controls(mut w: impl std::io::Write, b: bool) {
    let _ = write!(w, "first\nsecond");
    let _ = writeln!(w);
    let _ = format!("{b}");
    assert!(b, "required");
    macro_rules! todo { () => { () } }
    macro_rules! print { ($s:literal) => { () } }
    todo!();
    print!("local\n");
}
