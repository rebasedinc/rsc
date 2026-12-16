#![allow(unused)]
use std::borrow::Cow;
use std::collections::LinkedList;
use std::rc::Rc;
use std::sync::{Mutex, Arc};

struct Storage<'a> {
    boxed: Box<Vec<u8>>,
    nested: Option<Option<u8>>,
    list: LinkedList<u32>,
    buffer: Rc<String>,
    locked: Rc<Mutex<u32>>,
    redundant: Box<Box<u8>>,
    owned: Cow<'a, String>,
    small: Vec<Box<u8>>,
    reference: &'a Box<u32>,
    double: &'a mut &'a mut u32,
    input: &'a Option<&'a u8>,
    plain: Box<u8>,
    flat: Option<u32>,
    shared: Arc<Mutex<u32>>,
    text: Cow<'a, str>,
    large: Vec<Box<[u8; 4096]>>,
    value: &'a u32,
    single: &'a mut u32,
    deep: Vec<Vec<Vec<Vec<Vec<Vec<u8>>>>>>,
    normal: Mutex<String>,
}

pub fn read(v: &Vec<u8>, o: &Option<u8>, f: &Box<u32>) -> Result<u8, ()> { Err(()) }
pub fn valid(v: &[u8], o: Option<&u8>, f: &u32) -> Result<u8, String> { Ok(1) }
pub struct Exported {
    pub buffer: Rc<String>,
    pub nested: Option<Option<u32>>,
}
fn private(o: &Option<u8>) {}
fn locks() {
    let _flag = Mutex::new(false);
    let _total = Mutex::new(0usize);
    let _index = Mutex::new(0i32);
    let _name = Mutex::new(String::new());
}
