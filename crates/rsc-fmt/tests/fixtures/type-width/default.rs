type FxLikeMap = HashMap<
    String,
    usize,
    std::hash::BuildHasherDefault<std::collections::hash_map::DefaultHasher>,
>;
trait Api {
    fn get(
        &mut self,
        key: wasmtime::component::__internal::String,
    ) -> impl ::core::future::Future<Output = Option<wasmtime::component::__internal::String>> + Send;
    fn nested(
        &mut self,
    ) -> impl ::core::future::Future<
        Output = Result<Option<wasmtime::component::__internal::String>, Error>,
    > + Send;
}
type FnType =
    Box<dyn Fn(Range<Anchor>, bool, Pixels, &Entity<Editor>, &mut Window, &mut App) -> AnyElement>;
type LoadStoreAllSizes = wasmtime::component::__internal::Vec<(
    wasmtime::component::__internal::String,
    u8,
    i8,
    u16,
    i16,
    u32,
    i32,
    u64,
    i64,
    bool,
    char,
)>;
type MyVersionOfTheCustomMap =
    std::collections::HashMap<String, custom::SpecializedName, std::hash::BuildHasherDefault<u16>>;
fn typed(v: Outer<First, Second<Left, Right>, long_namespaced_type::LongIdentifierHere>) {}
pub fn exit_on_all_closed(
    mut app_exit_writer: MessageWriter<AppExit>,
    windows: Query<(), With<Window>>,
) {
}
