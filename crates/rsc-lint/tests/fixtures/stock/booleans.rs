#![allow(unused)]
fn other(x:bool)->bool{x}
fn decisions(a:bool,b:bool,s:&str, v:Option<u8>,mut x:bool,n:u8) {
    let _ = a == true;
    let _ = a == b;
    let _ = if a { 1 } else { 0 };
    let _ = if a { 2 } else { 0 };
    let _ = s == "";
    let _ = s == "a";
    let _ = s.len() == 0;
    let _ = s.len() == 1;
    let _ = if !a { 2 } else { 3 };
    let _ = if a { 2 } else { 2 };
    let _ = if a { 2 } else if a { 3 } else { 4 };
    let _ = if a { Some(2) } else { None };
    let _ = if a { true } else { false };
    let _ = if a { b } else { false };
    if a { x=true; } else { x=false; }
    if a { x=b; } else { x=a; }
    if a {}
    if a { if b { other(a); } }
    if a { other(a); } else { if b { other(b); } }
    if n < 5 { other(a); } else if n > 5 { other(b); } else { other(x); }
    let _ = !(!a || !b);
    let _ = a || (a && b);
    let _ = a || b;
    if a { panic!("bad"); }
    if b { other(a); }
    let _ = v == None;
    let _ = v == Some(3);
}
fn inverse(a:bool)->bool { !!a }
fn simple(v:Option<u8>)->bool { !v.is_some() }
