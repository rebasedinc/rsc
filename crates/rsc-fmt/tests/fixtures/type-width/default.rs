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
pub type PFN_vkGetPhysicalDeviceQueueFamilyPerformanceQueryPassesKHR =
    unsafe extern "system" fn(
        physical_device: PhysicalDevice,
        p_performance_query_create_info: *const QueryPoolPerformanceCreateInfoKHR<'_>,
        p_num_passes: *mut u32,
    );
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
mod e {
    mod a {
        mod b {
            mod c {
                impl Guest {
                    fn load() {
                        let roundtrip_flag1 = *_instance
                            .get_typed_func::<(Flag1,), (Flag1,)>(
                                &mut store,
                                &self.roundtrip_flag1,
                            )?
                            .func();
                        let tuple_string_list = *_instance
                            .get_typed_func::<(&[(u8, wasmtime::component::__internal::String)],), (
                                wasmtime::component::__internal::Vec<(
                                    wasmtime::component::__internal::String,
                                    u8,
                                )>,
                            )>(&mut store, &self.tuple_string_list)?
                            .func();
                    }
                }
            }
        }
    }
}
mod a {
    mod b {
        mod c {
            mod d {
                trait Boundary {
                    fn result(
                        &self,
                        long_parameter: Outer<Outer<AnExistingType>>,
                        other: AnotherLongParameter,
                    ) -> wasmtime::component::__internal::Vec<
                        wasmtime::component::__internal::Vec<u32>,
                    >;
                }
                impl Guest {
                    fn result(
                        &self,
                        long_parameter: Outer<Outer<AnExistingType>>,
                        other: AnotherLongParameter,
                    ) -> wasmtime::component::__internal::Vec<
                        wasmtime::component::__internal::Vec<u32>,
                    > {
                        run()
                    }
                    fn typed(
                        &self,
                    ) -> wasmtime::component::TypedFunc<
                        (&[u32], &[u32]),
                        ((
                            wasmtime::component::__internal::Vec<u32>,
                            wasmtime::component::__internal::Vec<u32>,
                        ),),
                    > {
                        unsafe {
                            wasmtime::component::TypedFunc::<
                                (&[u32], &[u32]),
                                ((
                                    wasmtime::component::__internal::Vec<u32>,
                                    wasmtime::component::__internal::Vec<u32>,
                                ),),
                            >::new_unchecked(self.simple_list3)
                        }
                    }
                }
            }
        }
    }
}
trait ServiceBounds: Send + Sync {
    type WsService: 'static
        + Service<Request = WsCommand, Response = WsResponse, Error = ServerError>;
    type Brief: Send + Sync;
}
trait LongProvider:
    FirstLongSupertrait + AnotherLongSupertrait + YetAnotherLongSupertrait + FinalProviderTrait
{
}
trait SizedAlias {
    type Complex: 'static + Service<Request = WsCommand, Response = WsResponse, Error = ServerError>;
}
