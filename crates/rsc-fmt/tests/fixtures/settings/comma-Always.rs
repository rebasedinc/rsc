use a::{
    a_first_function_name, a_fourth_function_name, a_second_function_name, a_third_function_name,
};
#[derive(Clone, Copy,)]
struct A {
    a: u8,
    b: u8,
}
struct B(u8, u8,);
enum C {
    D,
    E(u8,),
    F { a: u8, },
}
fn f(a: u8, b: Vec<u8,>,) {
    g(a, b,);
    let h = [1, 2, 3,];
    let i = (1,);
    let (j, k,) = l;
    let A { a, b, } = m;
    let A { a, .. } = m;
    let n = A { a: 1, b: 2, };
    let n = A { a: 1, ..o };
    o::<u8, u8,>(|p, q| r, vec![1, 2], s![1, 2], (1, 2,),);
    match o {
        1 => 2,
        3 => {
            p();
        }
        4 => q,
        _ => 5,
    }
    match r {
        1 => 2,
        _ => {
            p();
            q();
        }
    }
}
fn s<T, U,>(a_parameter: AType, another_parameter: AnotherType, a_third_parameter: AThirdType,) -> E
where
    T: A,
    U: B,
{
    a_function_with_a_long_name(
        an_argument_name,
        another_argument_name,
        a_third_argument_name,
        a_fourth,
    );
    let t = [
        an_element_with_a_name,
        another_element_with_a_name,
        a_third_element_with_a_name,
        a_fourth,
    ];
    let A {
        a_first_field_name,
        a_second_field_name,
        a_third_field_name,
        a_fourth_field_name,
        ..
    } = m;
}
type T = fn(
    a_parameter: AType,
    another_parameter: AnotherType,
    a_third_parameter: AThirdType,
) -> AResultType;
type U = (fn(u8, u8,) -> u8, F<u8, u8,>, G(u8, u8,) -> u8,);
extern "C" {
    fn u(a_parameter: AType, another_parameter: AnotherType, a_third_parameter: AThirdType, ...);
}
