type A = Box<dyn B + C + 'static>;
fn f<T: D + E>(a: impl D + E, b: F<G = u8, H = u16>) -> impl I<J = u8> + 'static where T: K<L = u8> + M {}
trait N: O + P { type Q: R + S; }
fn g(a: &(dyn AFirstTraitWithALongName + ASecondTraitWithALongName + AThirdTraitWithALongName + Send)) {}
struct T<U = u8>(U);
impl<U> V for W where U: AFirstTraitWithALongName + ASecondTraitWithALongName + AThirdTraitWithALongName {}
