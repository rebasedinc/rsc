macro_rules! which { ((($name:ident))) => { 1 }; (($name:ident)) => { 2 }; }
const WHICH:u8=which!(((x)));
const _:()=assert!(WHICH == 1);
const JOINT:bool=joint!(a+-b);
fn hashes(){tokens!(# # #);tokens!(x, ,y);}
