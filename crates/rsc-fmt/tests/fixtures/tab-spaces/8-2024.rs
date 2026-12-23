#![allow(
        unused_variables,
        unused_imports,
        dead_code,
        unreachable_patterns,
        clippy::too_many_arguments,
        clippy::type_complexity
)]
use std::{
        collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
        fmt::{Debug, Display},
        sync::{Arc, Mutex},
};

#[derive(
        Clone,
        Copy,
        Debug,
        Default,
        PartialEq,
        Eq,
        PartialOrd,
        Ord,
        Hash,
        Serialize,
        Deserialize,
        JsonSchema,
)]
struct Unit;

/// The rows of a block comment move with their first row.
enum Shape {
        /* one
        two
          three */
        Point {
                x: f64,
                y: f64,
        },
        Line(
                VeryLongTypeNameForTheFirstPoint,
                VeryLongTypeNameForTheSecondPoint,
                VeryLongTypeNameForTheThird,
        ),
        Empty {},
}

struct Empty {
        /* one
        two */
}

type Handler<'a> = Box<
        dyn FnMut(&'a mut VeryLongContextTypeName, VeryLongMessageTypeName) -> BoxFuture<'a, ()>
                + Send,
>;

trait Store<Key, Value>:
        Clone + Debug + Send + Sync + 'static + SomeOtherTraitWithALongName + AnotherTrait
where
        Key: Ord,
{
        type Item<'a>: Iterator<Item = &'a Value>
                + ExactSizeIterator
                + DoubleEndedIterator
                + FusedIterator
        where
                Self: 'a;
        fn get(
                &self,
                key: &Key,
                default_value_for_a_missing_key: Value,
                another_parameter: usize,
        ) -> Option<&Value>;
}

impl<KeyTypeParameter, ValueTypeParameter> SomeRatherLongTraitName<KeyTypeParameter>
        for SomeRatherLongTypeName<ValueTypeParameter>
where
        KeyTypeParameter: Ord + Debug,
        ValueTypeParameter: Clone,
{
        const LIMITS: [usize; 4] = [
                1_000_000_000_000,
                2_000_000_000_000,
                3_000_000_000_000,
                4_000_000_000_000,
                5,
        ];
}

pub struct Tuple<T>(
        pub VeryLongTypeNameForTheFirstField<T>,
        pub VeryLongTypeNameForTheSecondField<T>,
)
where
        T: Clone;

macro_rules! rules {
        ($name:ident, $value:expr) => {
                struct $name {
                        a: u8,
                        b: u8,
                }
                impl $name {
                        fn new() -> Self {
                                Self {
                                        a: $value,
                                        b: compute($value),
                                }
                        }
                }
        };
        ($value:expr) => {
                let x = $value;
                if x > 0 {
                        call(
                                x,
                                "a long argument that fills the row",
                                "another long argument",
                                x + 1,
                        )
                }
        };
}

fn body(
        first: usize,
        second: &str,
) -> Result<Vec<String>, Box<dyn std::error::Error + Send + Sync + 'static>> {
        // A comment.
        let value = Record {
                name: first_function_name(first),
                other: second_function_name(second),
                last: 1,
        };
        let Some(found) = table
                .get(&first_function_name(first))
                .or_else(|| fallback(second))
        else {
                return Err(error("nothing"));
        };
        let sum = first_operand_with_a_long_name * second_operand_with_a_long_name
                + third_operand_with_a_long_name
                - 1;
        let chained = service
                .connect(address)
                .timeout(Duration::from_secs(30))
                .retry(3)
                .build()
                .map_err(convert)?
                .start();
        let a =
                b.iter().map(|x| {
                        let y = x + 1;
                        y * 2
                })
                .filter(|y| y % 3 == 0)
                .collect::<Vec<_>>();
        f(|x| x + 1)
                .map(|value_with_a_long_name| {
                        another_function_with_a_long_name(value_with_a_long_name, 2)
                })
                .run();
        let list = vec![
                first_function_name(first, second);
                some_rather_long_function_name(first) + another_function(second)
        ];
        let assigned: BTreeMap<VeryLongTypeNameForTheKey, VeryLongTypeNameForTheValue> =
                make_the_table_from_nothing(first, 2);
        match value {
                Shape::Point { x, y }
                        if x > 0.0
                                && y > 0.0
                                && some_rather_long_condition(x, y)
                                && another_condition(x) =>
                {
                        ()
                }
                Shape::Line(first_point, second_point, third_point) if check(first_point) => {
                        call(first_point);
                }
                First | Second | Third | Fourth | Fifth | Sixth | Seventh | Eighth | Ninth
                | Tenth | Eleventh | Twelfth => one(),
                // Two.
                _ => some_rather_long_function_name(
                        first_argument_with_a_long_name,
                        second_argument_with_a_long_name,
                        3,
                ),
        }
        if first_condition_with_a_long_name && second_condition_with_a_long_name
                || third_condition_with_a_long_name
        {
                println!(
                        "{} {} {}",
                        first_argument_with_a_long_name,
                        second_argument_with_a_long_name,
                        third_argument
                );
        } else if let Pattern::Variant {
                field_with_a_long_name: Some(inner),
                another_field_with_a_name,
                last,
        } = found
        {
                ok(Err(some_rather_long_function_name(
                        first_argument_with_a_long_name,
                        second_argument_with_a_long_name,
                )))
        }
        let index = table[first_function_name(first_argument_with_a_long_name)
                + second_function_name(second_argument)];
        assert!(
                first_argument_with_a_long_name.is_ready(),
                "a message with {} and {}",
                first_function_name(1),
                second
        );
        /* The end
        of the block. */
}

mod inline {
        pub(crate) fn inside() {}
}

extern "C" {
        fn foreign(first: usize);
        static VALUE: usize;
}

impl<FirstTypeParameter, SecondTypeParameter, ThirdTypeParameter, FourthTypeParameter>
        Holder<FirstTypeParameter>
{
}
impl
        SomeRatherLongTraitNameWithManyWords<
                FirstTypeArgument,
                SecondTypeArgument,
                ThirdTypeArgument,
                FourthTypeArg,
        > for S
{
}
impl SomeRatherLongTraitName<FirstTypeArgument, SecondTypeArgument>
        for SomeRatherLongTypeName<ThirdType, FourthType, Fifth>
{
}

type Commented<T> /* one */ = Vec<T>;
const COMMENTED: usize = // two
        1;
trait Alias {
        type Item<'a>
                = SomeRatherLongTypeNameWithArguments<'a, Self>
        where
                Self: 'a;
}
const VERY_LONG_NAME_OF_A_CONSTANT_ITEM:
        some_module::another_module::SomeRatherLongTypeNameInAnotherModule = 1;
static TABLE: fn(
        VeryLongTypeNameForTheFirstParameter,
        VeryLongTypeNameForTheSecondParameter,
        Third,
) -> Option<T> = f;

items!(
        struct First {
                a: u8,
        }
        fn second() {
                third();
        }
);
lazy_static! {
        static ref FIRST: Mutex<HashMap<VeryLongKeyTypeName, VeryLongValueTypeName>> =
                Mutex::new(HashMap::with_capacity(16));
}

macro_rules! limit {
        ($a:expr) => {
                let value_with_a_long_name =
                        first_function_name(second_function_name($a), third_nam);
                value
        };
}

fn rare(
        shared: &(
                 dyn SomeRatherLongTraitName<FirstTypeArgument>
                         + AnotherRatherLongTraitName<SecondType>
                         + Send
                         + Sync
         ),
) {
        let grouped = (
                // one
                first + second
        );
        let record = Record {
                a_field_with_a_name_of_more_than_fifty_columns_in_total_here:
                        a_value_with_a_name_of_forty_columns_or_so,
        };
        for variable_with_a_long_name in
                some_module_name::another_module_name::SOME_CONSTANT_WITH_A_RATHER_LONG_NAME
        {
        }
        let text = "first
abc"
        .first_method_with_a_long_name()
        .second_method_with_a_long_name()
        .third_method_with_a_long_name()
        .fourth();
        match value {
                #![allow(dead_code)]
                Some(Some(Some(Some(Point {
                        first_field_with_a_name,
                        second_field_with_a_name,
                        third_field_with_a_name,
                })))) if last => one(),
                abcde if values.iter().any(|value| {
                        first(value);
                        second(value)
                }) =>
                {
                        two()
                }
                Point {
                        field_with_a_rather_long_name:
                                some_module_name::another_module_name::SomeRatherLongTypeName::Variant,
                        ..
                } => (),
                Point {
                        #[cfg(test)]
                                first_field: Some(_),
                        #[cfg(test)]
                                second_field_with_a_long_name: AnotherPattern(..),
                        third,
                } => (),
        }
        let some = Some(first_condition_with_a_long_name
                && second_condition_with_a_long_name
                && third_condition_name);
        let sum = x + some_rather_long_function_name(
                first_argument_with_a_long_name,
                second_argument_with_a_long_name,
        );
        let same = abcdef
                == some_rather_long_function_name(
                        first_argument_with_a_long_name,
                        second_argument_with_a_name,
                );
        let equal = some_rather_long_function_name(first_argument_with_a_name)
                == another_function_name(second_argument);
        let list = values.iter().map(|value| {
                value.first_method_with_a_long_name(argument)
                        .second_method_with_a_name(argument)
                        .third()
        });
        /* one
        two
        three */
}

cfg_select! {
        unix => {
                mod first;
        }
        _ => {
                mod second;
        }
}

fn select() -> usize {
        cfg_select! {
                unix => 1,
                _ => {
                        first();
                        second()
                }
        }
}
