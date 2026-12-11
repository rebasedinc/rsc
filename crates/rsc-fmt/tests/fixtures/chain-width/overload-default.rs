struct Function(usize);
trait IntoFunction {
    fn into_function(self) -> Function;
}
impl<T: Fn()> IntoFunction for T {
    fn into_function(self) -> Function {
        Function(1)
    }
}
impl Function {
    fn with_overload(self, other: Function) -> Self {
        Self(self.0 + other.0)
    }
}
fn simple<T>() {}
fn overload(func: Function) -> Function {
    func.with_overload(
        simple::<i16>.into_function().with_overload(
            simple::<i32>
                .into_function()
                .with_overload(simple::<i64>.into_function()),
        ),
    )
}
fn nested(func: Function, other_arg_var: Function, live: bool) {
    if live {
        if live {
            if live {
                if live {
                    func.with_overload(
                        simple::<i16>.into_function().with_overload(
                            simple::<i32>.into_function().with_overload(other_arg_var),
                        ),
                    );
                }
            }
        }
    }
}
fn main() {
    println!("{}", overload(Function(1)).0);
    nested(Function(1), Function(1), true);
}
