//! A dereference must remain the receiver. A local function named replace must keep its call.
#![warn(clippy::mem_replace_option_with_none, clippy::mem_replace_option_with_some, clippy::mem_replace_with_default)]
pub fn take(p: &mut Option<u8>) -> Option<u8> {
    std::mem::replace(&mut *p, None)
}
pub fn set(p: &mut Option<u8>) -> Option<u8> {
    std::mem::replace(&mut *p, Some(2))
}
pub fn boxed(mut p: Box<Option<u8>>) -> Option<u8> {
    std::mem::replace(&mut *p, None)
}
pub fn keep(p: &mut Option<u8>) -> Option<u8> {
    mod mem {
        pub fn replace(_: &mut Option<u8>, value: Option<u8>) -> Option<u8> { value }
    }
    mem::replace(p, Some(2))
}
// The function returns Option but has different semantics from the standard constructor.
pub fn local(p: &mut Option<u8>) -> Option<u8> {
    fn Some(_: u8) -> Option<u8> { None }
    std::mem::replace(p, Some(2))
}
