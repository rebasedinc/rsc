pub struct Data<'a>(
    pub &'a &'static str,
    pub(crate) [u8; 3],
    pub(super) *const T,
    pub(crate) (i32, u32),
    pub <T as Link>::Item,
);
type Items<'a> = Vec<&'a <T as Link>::Item>;
fn check<T: Link>(arg: &mut <T as Link>::Item) -> i32 {
    if <T as Link>::ACTIVE {
        run();
    }
    match <T as Link>::call() {
        a => go(a),
    }
    return <T as Link>::answer();
}
pub type DecodingHook =
    Box<dyn for<'a> Fn(GenericReader<'a>) -> ImageResult<Box<dyn ImageDecoder + 'a>> + Send + Sync>;
type Never = <fn() -> ! as FnRet>::Output;
type Bundle = <variadic!(Users, Streams) as WithFactory>::Bundle;
