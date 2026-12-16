#![allow(unused,unreachable_patterns)]
enum Item { A, B, C }
struct Record { x:u8, y:u8 }
struct Wrap(u8);
fn inspect(v:Option<u8>, r:Result<u8,u8>, x:u8, flag:bool, s:&str, k:Item, a:Record, w:Wrap) {
    let _ = match v { Some(t)=>Some(t+1), None=>None };
    let _ = match v { Some(t) if t>2=>Some(t), _=>None };
    let _ = match v { Some(t)=>Some(t), None=>None };
    let _ = match v { Some(t)=>t, None=>7 };
    let _ = match v { Some(t)=>t, None=>0 };
    let _ = match v { Some(t)=>true, None=>false };
    let _ = match r { Ok(t)=>Some(t), Err(_)=>None };
    let _ = match r { Ok(t)=>t, Err(_)=>panic!() };
    let _ = match &v { &Some(t)=>t+1, &None=>2 };
    let _ = match flag { true=>1, false=>2 };
    let _ = match x { 1..=5=>1, 3..=6=>2, _=>3 };
    let _ = match x { 1=>1, 2=>1, _=>3 };
    let _ = match x { 1|_=>1 };
    let _ = match x { 1=>true, _=>false };
    let _ = match x { _=>99 };
    let _ = match k { Item::A=>1, Item::B=>2, _=>3 };
    let _ = match k { Item::A=>1, _=>2 };
    let _ = match s.to_lowercase().as_str() { "YES"=>1, _=>0 };
    let _ = match v { Some(t) if t == 3=>1, _=>2 };
    match v { Some(t)=>println!("{t}"), None=>() }
    match v { Some(t)=>println!("{t}"), None=>{ println!("none"); println!("missing"); } }
    if let Some(_) = v { println!("present"); }
    let Record { x,y,.. } = a;
    let num = match w { Wrap(value)=>value };
}
fn refs(v:&Option<String>) -> Option<&String> {
    match *v { Some(ref x)=>Some(x), None=>None }
}
fn nested(v:Option<Option<u8>>){
    if let Some(inner)=v { if let Some(t)=inner {println!("{t}");} }
}
fn early() -> Result<(),u8> { Err(4)?; Ok(()) }
fn guard(m:&std::sync::Mutex<Vec<u8>>) {
    match m.lock().unwrap().len() { 1=>println!("one"), _=>() }
}
fn filtered(a:Option<u8>) -> Option<u8> {
    match a { Some(v) => if v>3 {Some(v)} else {None}, None => None }
}
