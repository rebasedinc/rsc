//! Literal driver records. Retain proposals here even when the candidate must withhold them.
use super::{
    batches::{MACHINE, PLACEHOLDERS, REVIEW, UNSPECIFIED},
    corpus::warning,
    spelling::Finding,
};

pub(super) fn imports(_native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::missing_enforced_import_renames",
            42..68,
            "this import should be renamed",
            &[(42..68, MACHINE, "std::collections::BTreeMap as Map")],
        ),
        warning(
            "clippy::unused_trait_names",
            84..89,
            "importing trait that is only used anonymously",
            &[(89..89, MACHINE, " as _")],
        ),
        warning(
            "clippy::std_instead_of_alloc",
            42..45,
            "used import from `std` instead of `alloc`",
            &[(42..45, MACHINE, "alloc")],
        ),
        warning(
            "clippy::std_instead_of_core",
            74..77,
            "used import from `std` instead of `core`",
            &[(74..77, MACHINE, "core")],
        ),
        warning(
            "clippy::alloc_instead_of_core",
            95..100,
            "used import from `alloc` instead of `core`",
            &[(95..100, MACHINE, "core")],
        ),
        warning(
            "clippy::std_instead_of_alloc",
            120..123,
            "used import from `std` instead of `alloc`",
            &[(120..123, MACHINE, "alloc")],
        ),
        warning(
            "clippy::wildcard_imports",
            190..199,
            "usage of wildcard import",
            &[(190..199, MACHINE, "values::{A, B}")],
        ),
        warning(
            "clippy::enum_glob_use",
            230..238,
            "usage of wildcard import for enum variants",
            &[(230..238, MACHINE, "Color::{Red, Blue}")],
        ),
        warning(
            "clippy::redundant_pub_crate",
            252..276,
            "pub(crate) struct inside private module",
            &[(252..262, MACHINE, "pub")],
        ),
        warning(
            "clippy::use_self",
            337..342,
            "unnecessary structure name repetition",
            &[(337..342, MACHINE, "Self")],
        ),
        warning(
            "clippy::use_self",
            345..350,
            "unnecessary structure name repetition",
            &[(345..350, MACHINE, "Self")],
        ),
        warning(
            "clippy::absolute_paths",
            427..468,
            "consider bringing this path into scope with the `use` keyword",
            &[],
        ),
    ]
}

pub(super) fn spelling(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::disallowed_script_idents",
            191..203,
            "identifier `привет` has a Unicode script that is not allowed by configuration: Cyrillic",
            &[],
        ),
        warning("clippy::excessive_nesting", 247..282, "this block is too nested", &[]),
        warning(
            "clippy::definition_in_module_root",
            0..17,
            "definition in module root file",
            &[],
        ),
        warning(
            "clippy::four_forward_slashes",
            18..56,
            "this item has comments with 4 forward slashes (`////`). These look like doc comments, but they aren't",
            if native {
                &[]
            } else {
                &[(18..37, MACHINE, "/// Four slashes.\n")]
            },
        ),
        warning(
            "clippy::invisible_characters",
            77..84,
            "invisible character detected",
            if native {
                &[]
            } else {
                &[(77..84, MACHINE, "\"a\\u{200B}b\"")]
            },
        ),
        warning(
            "clippy::non_ascii_literal",
            77..84,
            "literal non-ASCII character detected",
            if native {
                &[]
            } else {
                &[(77..84, MACHINE, "\"a\\u{200b}b\"")]
            },
        ),
        warning(
            "clippy::non_ascii_literal",
            113..117,
            "literal non-ASCII character detected",
            if native {
                &[]
            } else {
                &[(113..117, MACHINE, "\"\\u{e9}\"")]
            },
        ),
        warning(
            "clippy::non_ascii_literal",
            129..134,
            "literal non-ASCII character detected",
            if native {
                &[]
            } else {
                &[(129..134, MACHINE, "\"\\u{e9}\"")]
            },
        ),
        warning(
            "clippy::min_ident_chars",
            161..162,
            "this identifier is 2 characters too short",
            &[],
        ),
        warning(
            "clippy::unicode_not_nfc",
            356..361,
            "non-NFC Unicode sequence detected",
            if native { &[] } else { &[(356..361, MACHINE, "\"é\"")] },
        ),
    ]
}

pub(super) fn lifetimes(_native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::needless_lifetimes",
            30..32,
            "the following explicit lifetimes could be elided: 'a",
            &[(29..33, MACHINE, ""), (41..44, MACHINE, ""), (51..54, MACHINE, "")],
        ),
        warning(
            "clippy::needless_lifetimes",
            78..80,
            "the following explicit lifetimes could be elided: 'a",
            &[(77..81, MACHINE, ""), (89..92, MACHINE, "")],
        ),
        warning(
            "clippy::extra_unused_lifetimes",
            158..160,
            "this lifetime isn't used in the function definition",
            &[],
        ),
        warning(
            "clippy::type_repetition_in_bounds",
            245..251,
            "type `T` has already been used as a bound predicate",
            &[],
        ),
        warning(
            "clippy::type_repetition_in_bounds",
            253..259,
            "type `T` has already been used as a bound predicate",
            &[],
        ),
        warning(
            "clippy::needless_maybe_sized",
            280..286,
            "`?Sized` bound is ignored because of a `Sized` requirement",
            &[(277..286, REVIEW, "")],
        ),
        warning(
            "clippy::implied_bounds_in_impls",
            343..360,
            "this bound is already specified as the supertrait of `ExactSizeIterator`",
            &[(343..363, MACHINE, ""), (380..380, MACHINE, "<Item=u8>")],
        ),
        warning(
            "clippy::mismatching_type_param_order",
            441..442,
            "`Pair` has a similarly named generic type parameter `B` in its declaration, but in a different order",
            &[],
        ),
        warning(
            "clippy::mismatching_type_param_order",
            443..444,
            "`Pair` has a similarly named generic type parameter `A` in its declaration, but in a different order",
            &[],
        ),
        warning(
            "clippy::unnecessary_literal_bound",
            511..515,
            "returning a `str` unnecessarily tied to the lifetime of arguments",
            &[(511..515, MACHINE, "&'static str")],
        ),
        warning(
            "clippy::elidable_lifetime_names",
            601..603,
            "the following explicit lifetimes could be elided: 'a, 'b",
            &[
                (600..607, MACHINE, ""),
                (619..621, MACHINE, "'_"),
                (630..633, MACHINE, ""),
            ],
        ),
        warning(
            "clippy::trait_duplication_in_bounds",
            697..713,
            "these bounds contain repeated elements",
            &[(697..713, MACHINE, "Clone + Copy")],
        ),
        warning(
            "clippy::extra_unused_type_parameters",
            738..741,
            "type parameter `T` goes unused in function definition",
            &[(738..741, REVIEW, "")],
        ),
    ]
}

pub(super) fn traits(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::derive_ord_xor_partial_ord",
            100..189,
            "you are implementing `Ord` explicitly but have derived `PartialOrd`",
            &[],
        ),
        warning(
            "clippy::missing_trait_methods",
            100..117,
            "missing trait method provided by default: `max`",
            &[],
        ),
        warning(
            "clippy::missing_trait_methods",
            100..117,
            "missing trait method provided by default: `min`",
            &[],
        ),
        warning(
            "clippy::missing_trait_methods",
            100..117,
            "missing trait method provided by default: `clamp`",
            &[],
        ),
        warning(
            "clippy::derive_partial_eq_without_eq",
            199..208,
            "you are deriving `PartialEq` and can implement `Eq`",
            &[(199..208, MACHINE, "PartialEq, Eq")],
        ),
        warning(
            "clippy::derived_hash_with_manual_eq",
            242..246,
            "you are deriving `Hash` but have implemented `PartialEq` explicitly",
            &[],
        ),
        warning(
            "clippy::partialeq_ne_impl",
            326..352,
            "re-implementing `PartialEq::ne` is unnecessary",
            &[],
        ),
        warning(
            "clippy::expl_impl_clone_on_copy",
            402..463,
            "you are implementing `Clone` explicitly on a `Copy` type",
            &[],
        ),
        warning(
            "clippy::missing_trait_methods",
            402..423,
            "missing trait method provided by default: `clone_from`",
            &[],
        ),
        warning(
            "clippy::non_canonical_clone_impl",
            447..461,
            "non-canonical implementation of `clone` on a `Copy` type",
            &[(447..461, REVIEW, "{ *self }")],
        ),
        warning(
            "clippy::derive_ord_xor_partial_ord",
            497..500,
            "you are deriving `Ord` but have implemented `PartialOrd` explicitly",
            &[],
        ),
        warning(
            "clippy::missing_trait_methods",
            520..544,
            "missing trait method provided by default: `lt`",
            &[],
        ),
        warning(
            "clippy::missing_trait_methods",
            520..544,
            "missing trait method provided by default: `le`",
            &[],
        ),
        warning(
            "clippy::missing_trait_methods",
            520..544,
            "missing trait method provided by default: `gt`",
            &[],
        ),
        warning(
            "clippy::missing_trait_methods",
            520..544,
            "missing trait method provided by default: `ge`",
            &[],
        ),
        warning(
            "clippy::non_canonical_partial_ord_impl",
            520..630,
            "non-canonical implementation of `partial_cmp` on an `Ord` type",
            &[(603..629, UNSPECIFIED, "{ Some(self.cmp(b)) }")],
        ),
        warning(
            "clippy::missing_trait_methods",
            685..706,
            "missing trait method provided by default: `label`",
            &[],
        ),
        warning(
            "clippy::missing_trait_methods",
            946..978,
            "missing trait method provided by default: `source`",
            &[],
        ),
        warning(
            "clippy::missing_trait_methods",
            946..978,
            "missing trait method provided by default: `description`",
            &[],
        ),
        warning(
            "clippy::missing_trait_methods",
            946..978,
            "missing trait method provided by default: `cause`",
            &[],
        ),
        warning(
            "clippy::error_impl_error",
            746..751,
            "exported type named `Error` that implements `Error`",
            &[],
        ),
        warning(
            "clippy::fallible_impl_from",
            981..1060,
            "consider implementing `TryFrom` instead",
            &[],
        ),
        warning(
            "clippy::from_over_into",
            1061..1085,
            "an implementation of `From` is preferred since it gives you `Into<_>` for free where the reverse isn't true",
            if native {
                &[]
            } else {
                &[
                    (1066..1070, MACHINE, "From"),
                    (1071..1073, MACHINE, "Number"),
                    (1079..1085, MACHINE, "u8"),
                    (1089..1093, MACHINE, "from"),
                    (1094..1098, MACHINE, "val: Number"),
                    (1101..1103, MACHINE, "Self"),
                    (1104..1108, MACHINE, "val"),
                ]
            },
        ),
        warning(
            "clippy::infallible_try_from",
            1113..1140,
            "infallible TryFrom impl; consider implementing From instead",
            &[],
        ),
        warning(
            "clippy::try_from_instead_of_from_str",
            1236..1339,
            "`TryFrom<str>` could be `FromStr`",
            if native {
                &[]
            } else {
                &[(
                    1236..1339,
                    UNSPECIFIED,
                    "impl core::str::FromStr for Local {\n    type Err = ();\n\n    fn from_str(s: &str) -> Result<Self, Self::Err> {Ok(Self(0))}\n}",
                )]
            },
        ),
        warning(
            "clippy::inherent_to_string",
            1352..1399,
            "implementation of inherent method `to_string(&self) -> String` for type `Number`",
            &[],
        ),
        warning(
            "clippy::inherent_to_string_shadow_display",
            1412..1455,
            "type `Error` implements inherent method `to_string(&self) -> String` which shadows the implementation of `Display`",
            &[],
        ),
        warning(
            "clippy::to_string_trait_impl",
            1457..1529,
            "direct implementation of `ToString`",
            &[],
        ),
        warning(
            "clippy::default_trait_access",
            1553..1571,
            "calling `String::default()` is more clear than this expression",
            &[(1553..1571, UNSPECIFIED, "String::default()")],
        ),
    ]
}

pub(super) fn members(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::missing_docs_in_private_items",
            73..79,
            "missing documentation for a struct",
            &[],
        ),
        warning(
            "clippy::missing_docs_in_private_items",
            80..84,
            "missing documentation for a field",
            &[],
        ),
        warning(
            "clippy::missing_docs_in_private_items",
            90..95,
            "missing documentation for a field",
            &[],
        ),
        warning(
            "clippy::missing_docs_in_private_items",
            121..127,
            "missing documentation for an associated function",
            &[],
        ),
        warning(
            "clippy::self_named_constructors",
            118..152,
            "constructor `record` has the same name as the type",
            &[],
        ),
        warning(
            "clippy::missing_docs_in_private_items",
            160..166,
            "missing documentation for a method",
            &[],
        ),
        warning("clippy::unused_self", 167..172, "unused `self` argument", &[]),
        warning(
            "clippy::missing_docs_in_private_items",
            189..193,
            "missing documentation for a method",
            &[],
        ),
        warning(
            "clippy::missing_fields_in_debug",
            219..380,
            "manual `Debug` impl does not include all fields",
            &[],
        ),
        warning(
            "clippy::manual_non_exhaustive",
            381..426,
            "this seems like a manual implementation of the non-exhaustive pattern",
            if native {
                &[]
            } else {
                &[(381..381, REVIEW, "#[non_exhaustive]\n")]
            },
        ),
        warning(
            "clippy::missing_docs_in_private_items",
            415..422,
            "missing documentation for a field",
            &[],
        ),
        warning(
            "clippy::missing_inline_in_public_items",
            458..489,
            "missing `#[inline]` on a publicly callable function",
            &[],
        ),
        warning(
            "clippy::return_self_not_must_use",
            458..489,
            "missing `#[must_use]` attribute on a method returning `Self`",
            &[],
        ),
        warning(
            "clippy::missing_docs_in_private_items",
            494..502,
            "missing documentation for a function",
            &[],
        ),
        warning(
            "clippy::missing_docs_in_private_items",
            515..520,
            "missing documentation for a function",
            &[],
        ),
        warning(
            "clippy::field_reassign_with_default",
            566..580,
            "field assignment outside of initializer for an instance created with Default::default()",
            &[],
        ),
        warning(
            "clippy::needless_update",
            615..621,
            "struct update has no effect, all the fields in the struct have already been specified",
            &[],
        ),
        warning(
            "clippy::unnecessary_struct_initialization",
            634..650,
            "unnecessary struct building",
            &[(634..650, MACHINE, "sample")],
        ),
        warning(
            "clippy::used_underscore_items",
            696..704,
            "used underscore-prefixed item",
            &[],
        ),
        warning(
            "clippy::missing_inline_in_public_items",
            762..780,
            "missing `#[inline]` on a publicly callable function",
            &[],
        ),
        warning(
            "clippy::missing_docs_in_private_items",
            787..792,
            "missing documentation for a trait",
            &[],
        ),
        warning(
            "clippy::missing_docs_in_private_items",
            796..800,
            "missing documentation for a method",
            &[],
        ),
        warning(
            "clippy::missing_docs_in_private_items",
            872..879,
            "missing documentation for a function",
            &[],
        ),
        warning(
            "clippy::unneeded_struct_pattern",
            908..910,
            "struct pattern is not needed for a unit variant",
            &[(908..910, MACHINE, "")],
        ),
        warning(
            "clippy::same_name_method",
            186..205,
            "method's name is the same as an existing method in a trait",
            &[],
        ),
    ]
}

pub(super) fn branches(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::block_scrutinee",
            187..199,
            "this scrutinee is wrapped in a block",
            if native {
                &[]
            } else {
                &[
                    (187..199, REVIEW, "result()"),
                    (172..172, REVIEW, "let res = result();\n    "),
                    (187..199, REVIEW, "res"),
                ]
            },
        ),
        warning(
            "clippy::blocks_in_conditions",
            217..227,
            "omit braces around single expression condition",
            &[(217..227, MACHINE, "flag()")],
        ),
        warning(
            "clippy::branches_sharing_code",
            242..258,
            "all if blocks contain the same code at the start",
            if native {
                &[]
            } else {
                &[(242..258, UNSPECIFIED, "take(1);\n    if x>1 {")]
            },
        ),
        warning(
            "clippy::equatable_if_let",
            297..304,
            "this pattern matching can be expressed using equality",
            &[(297..304, MACHINE, "x == 3")],
        ),
        warning(
            "clippy::ignored_unit_patterns",
            347..348,
            "matching over `()` is more explicit",
            &[(347..348, MACHINE, "()")],
        ),
        warning(
            "clippy::manual_let_else",
            359..403,
            "this could be rewritten as `let...else`",
            if native {
                &[]
            } else {
                &[(359..403, PLACEHOLDERS, "let Some(value) = v else { return };")]
            },
        ),
        warning(
            "clippy::manual_range_patterns",
            416..421,
            "this OR pattern can be rewritten using a range",
            &[(416..421, MACHINE, "1..=3")],
        ),
        warning(
            "clippy::pattern_type_mismatch",
            457..464,
            "type of pattern does not match the expression type",
            &[],
        ),
        warning("clippy::ref_patterns", 493..498, "usage of ref pattern", &[]),
        warning(
            "clippy::needless_borrowed_reference",
            510..516,
            "this pattern takes a reference on something that is being dereferenced",
            &[(510..515, MACHINE, "")],
        ),
        warning("clippy::ref_patterns", 511..516, "usage of ref pattern", &[]),
        warning(
            "clippy::same_functions_in_if_condition",
            542..548,
            "these `if` branches have the same function call",
            &[],
        ),
        warning(
            "clippy::unnecessary_rest_pattern",
            624..642,
            "unnecessary rest pattern (`..`)",
            &[(639..641, MACHINE, "")],
        ),
        warning(
            "clippy::rest_pattern_accessible_field",
            654..666,
            "struct destructuring with rest (`..`)",
            &[(663..665, MACHINE, "other: _")],
        ),
        warning(
            "clippy::redundant_else",
            728..742,
            "redundant else block",
            &[(728..742, MACHINE, "take(1);")],
        ),
        warning(
            "clippy::needless_borrowed_reference",
            773..779,
            "this pattern takes a reference on something that is being dereferenced",
            &[(773..778, MACHINE, "")],
        ),
        warning("clippy::ref_patterns", 774..779, "usage of ref pattern", &[]),
        warning("clippy::ref_patterns", 967..972, "usage of ref pattern", &[]),
        warning(
            "clippy::useless_let_if_seq",
            1043..1079,
            "`if _ { .. } else { .. }` is an expression",
            if native {
                &[]
            } else {
                &[(1043..1079, PLACEHOLDERS, "let <mut> chosen = if flag { 4 } else { 3 };")]
            },
        ),
        warning(
            "clippy::needless_borrowed_reference",
            1101..1111,
            "this pattern takes a reference on something that is being dereferenced",
            &[(1101..1106, MACHINE, "")],
        ),
        warning("clippy::ref_patterns", 1102..1111, "usage of ref pattern", &[]),
        warning(
            "clippy::ref_binding_to_reference",
            1102..1111,
            "this pattern creates a reference to a reference",
            &[
                (1102..1111, MACHINE, "value"),
                (1152..1157, MACHINE, "&value"),
                (1159..1165, MACHINE, "value"),
            ],
        ),
    ]
}

pub(super) fn options(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::unnecessary_unwrap",
            338..348,
            "called `unwrap` on `v` after checking its variant with `is_some`",
            if native {
                &[]
            } else {
                &[(318..332, UNSPECIFIED, "if let Some(<item>) = v")]
            },
        ),
        warning(
            "clippy::panicking_unwrap",
            376..386,
            "this call to `unwrap()` will always panic",
            &[],
        ),
        warning(
            "clippy::assertions_on_result_states",
            80..98,
            "called `assert!` with `Result::is_ok`",
            &[(80..98, MACHINE, "r.unwrap()")],
        ),
        warning(
            "clippy::match_result_ok",
            104..125,
            "matching on `Some` with `ok()` is redundant",
            &[(104..125, MACHINE, "if let Ok(x) = r")],
        ),
        warning(
            "clippy::manual_option_as_slice",
            176..223,
            "manual implementation of `Option::as_slice`",
            &[(176..223, MACHINE, "v.as_slice()")],
        ),
        warning(
            "clippy::option_map_unit_fn",
            229..246,
            "called `map(f)` on an `Option` value where `f` is a closure that returns the unit type `()`",
            &[(229..247, MACHINE, "if let Some(x) = v { take(x) }")],
        ),
        warning(
            "clippy::result_map_unit_fn",
            252..269,
            "called `map(f)` on a `Result` value where `f` is a closure that returns the unit type `()`",
            &[(252..270, MACHINE, "if let Ok(x) = r { take(x) }")],
        ),
        warning(
            "clippy::unused_result_ok",
            306..312,
            "ignoring a result with `.ok()` is misleading",
            &[(306..312, REVIEW, "let _ = r")],
        ),
        warning(
            "clippy::option_if_let_else",
            422..450,
            "use Option::map_or instead of an if let/else",
            if native {
                &[]
            } else {
                &[(422..450, REVIEW, "v.map_or(0, |x| x + 1)")]
            },
        ),
        warning(
            "clippy::needless_question_mark",
            558..566,
            "enclosing `Some` and `?` operator are unneeded",
            &[(558..563, MACHINE, ""), (564..566, MACHINE, "")],
        ),
        warning("clippy::question_mark_used", 563..565, "the `?` operator was used", &[]),
        warning(
            "clippy::needless_question_mark",
            611..619,
            "enclosing `Some` and `?` operator are unneeded",
            &[(611..616, MACHINE, ""), (617..619, MACHINE, "")],
        ),
        warning("clippy::question_mark_used", 616..618, "the `?` operator was used", &[]),
        warning("clippy::question_mark_used", 663..665, "the `?` operator was used", &[]),
        warning(
            "clippy::unnecessary_wraps",
            678..715,
            "this function's return value is unnecessarily wrapped by `Result`",
            if native {
                &[]
            } else {
                &[(701..715, REVIEW, "u32"), (751..765, REVIEW, "v.unwrap()")]
            },
        ),
        warning(
            "clippy::panic_in_result_fn",
            678..766,
            "used `panic!()` or assertion in a function that returns `Result`",
            &[],
        ),
        warning(
            "clippy::unnecessary_wraps",
            767..797,
            "this function's return value is unnecessarily wrapped by `Result`",
            if native {
                &[]
            } else {
                &[(783..797, REVIEW, "u32"), (798..805, REVIEW, "n+2")]
            },
        ),
        warning(
            "clippy::single_option_map",
            807..859,
            "`fn` that only maps over argument",
            &[],
        ),
        warning(
            "clippy::unnecessary_map_on_constructor",
            909..928,
            "unnecessary `map` on constructor `Some(_)`",
            &[(909..928, MACHINE, "Some(single(x))")],
        ),
        warning("clippy::question_mark_used", 967..975, "the `?` operator was used", &[]),
        warning(
            "clippy::unwrap_in_result",
            1022..1049,
            "`unwrap` used in a function that returns a `Result`",
            &[],
        ),
        warning(
            "clippy::question_mark",
            1153..1181,
            "this block may be rewritten with the `?` operator",
            &[(1153..1181, MACHINE, "n?;")],
        ),
        warning(
            "clippy::needless_return_with_question_mark",
            1227..1234,
            "unneeded `return` statement with `?` operator",
            &[(1227..1234, MACHINE, "")],
        ),
        warning(
            "clippy::question_mark_used",
            1234..1242,
            "the `?` operator was used",
            &[],
        ),
    ]
}

pub(super) fn arithmetic(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::default_numeric_fallback",
            168..170,
            "default numeric fallback might occur",
            &[(168..170, REVIEW, "42_i32")],
        ),
        warning(
            "clippy::default_numeric_fallback",
            539..542,
            "default numeric fallback might occur",
            &[(539..542, REVIEW, "0.0_f64")],
        ),
        warning(
            "clippy::checked_conversions",
            122..139,
            "checked cast can be simplified",
            &[(122..139, MACHINE, "u8::try_from(a).is_ok()")],
        ),
        warning(
            "clippy::inverted_saturating_sub",
            203..204,
            "inverted arithmetic check before subtraction",
            &[(206..209, REVIEW, "a - b")],
        ),
        warning(
            "clippy::legacy_numeric_constants",
            259..272,
            "usage of a legacy numeric constant",
            &[(259..272, MACHINE, "u32::MAX")],
        ),
        warning("clippy::manual_checked_ops", 301..305, "manual checked division", &[]),
        warning(
            "clippy::mismatched_bit_width_type",
            370..401,
            "possible buggy implementation of `bit_width`",
            &[(370..401, REVIEW, "small.bit_width()")],
        ),
        warning(
            "clippy::non_zero_suggestions",
            468..487,
            "consider using `NonZeroU64::from()` for more efficient and type-safe conversion",
            if native {
                &[]
            } else {
                &[(468..487, MACHINE, "NonZeroU64::from(nz)")]
            },
        ),
        warning(
            "clippy::needless_nonzero_get",
            502..507,
            "unnecessary `get` before `leading_zeros`",
            &[(501..507, MACHINE, "")],
        ),
        warning(
            "clippy::neg_cmp_op_on_partial_ord",
            535..543,
            "the use of negated comparison operators on partially ordered types produces code that is hard to read and refactor, please consider using the `partial_cmp` method instead, to make it clear that the two values could be incomparable",
            &[],
        ),
        warning(
            "clippy::panicking_overflow_checks",
            573..578,
            "you are trying to use classic C overflow conditions that will fail in Rust",
            &[],
        ),
        warning(
            "clippy::lossy_float_literal",
            627..639,
            "literal cannot be represented as the underlying type without loss of precision",
            if native {
                &[]
            } else {
                &[(627..639, MACHINE, "16_777_216.0")]
            },
        ),
        warning(
            "clippy::imprecise_flops",
            651..662,
            "(e.pow(x) - 1) can be computed more accurately",
            if native {
                &[]
            } else {
                &[(651..662, MACHINE, "v.exp_m1()")]
            },
        ),
        warning(
            "clippy::suboptimal_flops",
            674..679,
            "multiply and add expressions may be calculated more efficiently and accurately",
            &[(674..679, MACHINE, "v.mul_add(v, v)")],
        ),
        warning(
            "clippy::suboptimal_flops",
            691..709,
            "log base can be expressed more clearly",
            if native {
                &[]
            } else {
                &[(691..709, MACHINE, "f.log(2.0f64)")]
            },
        ),
        warning(
            "clippy::manual_ilog2",
            732..752,
            "manually reimplementing `ilog2`",
            &[(732..752, MACHINE, "x.ilog2()")],
        ),
    ]
}

pub(super) fn expressions(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::manual_swap",
            159..181,
            "this looks like you are swapping `a` and `b` manually",
            &[(159..181, MACHINE, "std::mem::swap(&mut a, &mut b);")],
        ),
        warning(
            "clippy::almost_swapped",
            145..153,
            "this looks like you are trying to swap `a` and `b`",
            if native {
                &[]
            } else {
                &[(145..153, REVIEW, "std::mem::swap(&mut a, &mut b)")]
            },
        ),
        warning("clippy::temporary_assignment", 186..199, "assignment to temporary", &[]),
        warning(
            "clippy::redundant_type_annotations",
            205..220,
            "redundant type annotation",
            &[],
        ),
        warning(
            "clippy::redundant_closure",
            237..252,
            "redundant closure",
            &[(237..252, MACHINE, "u64::from")],
        ),
        warning(
            "clippy::redundant_closure_for_method_calls",
            271..288,
            "redundant closure",
            &[(271..288, MACHINE, "u32::count_ones")],
        ),
        warning(
            "clippy::redundant_closure_call",
            326..342,
            "try not to call a closure in the expression where it is declared",
            &[],
        ),
        warning(
            "clippy::needless_continue",
            386..394,
            "this `continue` expression is redundant",
            &[],
        ),
        warning(
            "clippy::needless_parens_on_range_literals",
            409..412,
            "needless parenthesis on range literals can be removed",
            &[(409..412, MACHINE, "0")],
        ),
        warning(
            "clippy::explicit_auto_deref",
            428..430,
            "deref which would be done by auto-deref",
            &[(428..430, MACHINE, "s")],
        ),
        warning(
            "clippy::semicolon_inside_block",
            478..489,
            "consider moving the `;` inside the block for consistent formatting",
            &[(488..489, MACHINE, ""), (486..486, MACHINE, ";")],
        ),
        warning(
            "clippy::semicolon_if_nothing_returned",
            555..561,
            "consider adding a `;` to the last statement for consistent formatting",
            &[(555..561, MACHINE, "foo(2);")],
        ),
        warning(
            "clippy::semicolon_outside_block",
            591..602,
            "consider moving the `;` outside the block for consistent formatting",
            &[(599..600, MACHINE, ""), (602..602, MACHINE, ";")],
        ),
        warning(
            "clippy::unnecessary_semicolon",
            621..622,
            "unnecessary semicolon",
            &[(621..622, MACHINE, "")],
        ),
    ]
}

pub(super) fn collections(_native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::map_entry",
            140..182,
            "usage of `contains_key` followed by `insert` on a `HashMap`",
            &[(140..182, MACHINE, "m.entry(key).or_insert(1);")],
        ),
        warning(
            "clippy::set_contains_or_insert",
            193..207,
            "usage of `HashSet::insert` after `HashSet::contains`",
            &[],
        ),
        warning(
            "clippy::manual_retain",
            228..269,
            "this expression can be written more simply using `.retain()`",
            &[(228..269, MACHINE, "v.retain(|x|*x>0)")],
        ),
        warning(
            "clippy::assert_is_empty",
            313..334,
            "used `assert!` to check that a value is empty",
            &[(319..319, MACHINE, "_eq"), (321..333, MACHINE, "v, [] as [u32; 0]")],
        ),
        warning(
            "clippy::collection_is_never_read",
            365..390,
            "collection is never read",
            &[],
        ),
        warning(
            "clippy::zero_sized_map_values",
            493..510,
            "map with zero-sized value type",
            &[],
        ),
        warning(
            "clippy::same_length_and_capacity",
            619..645,
            "usage of `Vec::from_raw_parts` with the same expression for length and capacity",
            &[],
        ),
        warning(
            "clippy::tuple_array_conversions",
            727..743,
            "it looks like you're trying to convert an array to a tuple",
            &[],
        ),
        warning(
            "clippy::manual_pop_if",
            776..812,
            "manual implementation of `Vec::pop_if`",
            &[(776..834, MACHINE, "list.pop_if(|x| *x>2);")],
        ),
    ]
}

pub(super) fn modules(_native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::nonstandard_macro_braces",
            146..161,
            "use of irregular braces for `print!` macro",
            &[(146..161, MACHINE, "print!{\"hello\"}")],
        ),
        warning(
            "clippy::mod_module_files",
            0..0,
            "`mod.rs` files are not allowed, found `tree/mod.rs`",
            &[],
        ),
        warning(
            "clippy::self_named_module_files",
            0..0,
            "`mod.rs` files are required, found `other.rs`",
            &[],
        ),
        warning(
            "clippy::crate_in_macro_def",
            118..123,
            "`crate` references the macro call's crate",
            &[(118..123, MACHINE, "$crate")],
        ),
        warning(
            "clippy::duplicate_mod",
            18..27,
            "file is loaded as a module multiple times: `flat.rs`",
            &[],
        ),
        warning(
            "clippy::items_after_test_module",
            339..348,
            "items after a test module",
            &[(325..325, MACHINE, "\nfn after(){}"), (369..382, MACHINE, "")],
        ),
        warning(
            "clippy::large_include_file",
            179..203,
            "attempted to include a large file",
            &[],
        ),
        warning(
            "clippy::arbitrary_source_item_ordering",
            267..272,
            "incorrect ordering of items (must be alphabetically ordered)",
            &[],
        ),
        warning(
            "clippy::tests_outside_test_module",
            306..325,
            "this function marked with `#[test]` is outside a `#[cfg(test)]` module",
            &[],
        ),
        warning(
            "clippy::redundant_test_prefix",
            309..321,
            "redundant `test_` prefix in test function name",
            &[(309..321, REVIEW, "example")],
        ),
    ]
}

pub(super) fn settings(_native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::disallowed_fields",
            86..91,
            "use of a disallowed field `std::ops::Range::start`",
            &[],
        ),
        warning(
            "clippy::disallowed_macros",
            118..134,
            "use of a disallowed macro `std::println`",
            &[],
        ),
        warning(
            "clippy::disallowed_methods",
            179..182,
            "use of a disallowed method `std::iter::Iterator::sum`",
            &[],
        ),
        warning(
            "clippy::disallowed_types",
            222..256,
            "use of a disallowed type `std::collections::HashMap`",
            &[],
        ),
        warning(
            "clippy::incompatible_msrv",
            331..350,
            "current MSRV (Minimum Supported Rust Version) is `1.56.0` but this item is stable since `1.70.0`",
            &[],
        ),
        warning(
            "clippy::cognitive_complexity",
            380..386,
            "the function has a cognitive complexity of (3/2)",
            &[],
        ),
    ]
}

pub(super) fn futures(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::non_send_fields_in_send_ty",
            163..192,
            "some fields in `Handle` are not safe to be sent to another thread",
            &[],
        ),
        warning(
            "clippy::future_not_send",
            254..254,
            "future cannot be sent between threads safely",
            &[],
        ),
        warning(
            "clippy::await_holding_lock",
            264..268,
            "this `MutexGuard` is held across an await point",
            &[],
        ),
        warning(
            "clippy::await_holding_refcell_ref",
            296..300,
            "this `RefCell` reference is held across an await point",
            &[],
        ),
        warning(
            "clippy::await_holding_invalid_type",
            321..325,
            "holding a disallowed type across an await point `std::string::String`",
            &[],
        ),
        warning(
            "clippy::manual_async_fn",
            477..525,
            "this function can be simplified using the `async fn` syntax",
            &[
                (477..525, MACHINE, "async fn manual() -> u8"),
                (525..536, MACHINE, "{1}"),
            ],
        ),
        warning(
            "clippy::future_not_send",
            552..587,
            "future cannot be sent between threads safely",
            &[],
        ),
        warning(
            "clippy::manual_async_fn",
            537..587,
            "this function can be simplified using the `async fn` syntax",
            &[
                (537..587, MACHINE, "async fn transfer() -> u8"),
                (587..648, MACHINE, "{ let value=Rc::new(3); pause().await; *value }"),
            ],
        ),
        warning(
            "clippy::arc_with_non_send_sync",
            692..717,
            "usage of an `Arc` that is not `Send` and `Sync`",
            &[],
        ),
        warning(
            "clippy::let_underscore_future",
            746..760,
            "non-binding `let` on a future",
            &[],
        ),
        warning(
            "clippy::let_underscore_lock",
            802..820,
            "non-binding `let` on a synchronization lock",
            &[],
        ),
        warning(
            "clippy::large_futures",
            980..985,
            "large future with a size of 2050 bytes",
            &[(980..985, UNSPECIFIED, "Box::pin(big())")],
        ),
        warning(
            "clippy::manual_noop_waker",
            1177..1192,
            "manual implementation of a no-op waker",
            &[],
        ),
        warning(
            "clippy::significant_drop_tightening",
            1264..1269,
            "temporary with significant `Drop` can be early dropped",
            if native {
                &[]
            } else {
                &[
                    (1260..1288, REVIEW, "\nlet n = m.lock().unwrap().len();"),
                    (1289..1307, REVIEW, ""),
                ]
            },
        ),
        warning(
            "clippy::redundant_async_block",
            1378..1398,
            "this async expression only awaits a single future",
            &[(1378..1398, MACHINE, "future")],
        ),
        warning(
            "clippy::async_yields_async",
            1423..1432,
            "an async construct yields a type which is itself awaitable",
            &[(1423..1432, REVIEW, "async {3}.await")],
        ),
        warning(
            "clippy::if_let_mutex",
            1468..1542,
            "calling `Mutex::lock` inside the scope of another `Mutex::lock` causes a deadlock",
            &[],
        ),
        warning(
            "clippy::unused_async_trait_impl",
            1614..1640,
            "unused `async` for async trait impl function with no `.await` statements",
            if native {
                &[]
            } else {
                &[
                    (1614..1620, REVIEW, ""),
                    (1632..1637, REVIEW, " -> impl Future<Output = u32>"),
                    (1638..1639, REVIEW, "std::future::ready(1)"),
                ]
            },
        ),
        warning(
            "clippy::unused_async",
            193..211,
            "unused `async` for function with no await statements",
            &[],
        ),
        warning(
            "clippy::unused_async",
            390..412,
            "unused `async` for function with no await statements",
            &[],
        ),
        warning(
            "clippy::unused_async",
            413..476,
            "unused `async` for function with no await statements",
            &[],
        ),
    ]
}

pub(super) fn iterators(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::copy_iterator",
            129..205,
            "you are implementing `Iterator` on a `Copy` type",
            &[],
        ),
        warning(
            "clippy::impl_hash_borrow_with_str_and_bytes",
            215..219,
            "the semantics of `Borrow<T>` around `Hash` can't be satisfied when both `Borrow<str>` and `Borrow<[u8]>` are implemented",
            &[],
        ),
        warning(
            "clippy::implicit_hasher",
            410..424,
            "parameter of type `HashMap` should be generalized over different hashers",
            if native {
                &[]
            } else {
                &[
                    (406..406, REVIEW, "<S: ::std::hash::BuildHasher>"),
                    (410..424, REVIEW, "HashMap<u8, u8, S>"),
                ]
            },
        ),
        warning(
            "clippy::iter_over_hash_type",
            426..439,
            "iteration over unordered hash-based type",
            &[],
        ),
        warning(
            "clippy::into_iter_without_iter",
            470..629,
            "`IntoIterator` implemented for a reference type without an `iter` method",
            if native {
                &[]
            } else {
                &[(
                    470..470,
                    UNSPECIFIED,
                    "\nimpl Values {\n    fn iter(&self) -> std::slice::Iter<'a,u8> {\n        <&Self as IntoIterator>::into_iter(self)\n    }\n}\n",
                )]
            },
        ),
        warning(
            "clippy::iter_without_into_iter",
            666..724,
            "`iter` method without an `IntoIterator` impl for `&Rows`",
            if native {
                &[]
            } else {
                &[(
                    656..656,
                    UNSPECIFIED,
                    "\nimpl IntoIterator for &Rows {\n    type Item = &u8;\n    type IntoIter = std::slice::Iter<'_, u8>;\n    fn into_iter(self) -> Self::IntoIter {\n        self.iter()\n    }\n}\n",
                )]
            },
        ),
        warning(
            "clippy::iter_not_returning_iterator",
            751..769,
            "this method is named `iter` but its return type does not implement `Iterator`",
            &[],
        ),
        warning(
            "clippy::manual_hash_one",
            875..885,
            "manual implementation of `BuildHasher::hash_one`",
            &[
                (821..848, MACHINE, ""),
                (853..870, MACHINE, ""),
                (875..885, MACHINE, "s.hash_one(&key)"),
            ],
        ),
        warning(
            "clippy::unused_peekable",
            997..999,
            "`peek` never called on `Peekable` iterator",
            &[],
        ),
        warning(
            "clippy::default_instead_of_iter_empty",
            908..944,
            "`std::iter::empty()` is the more idiomatic way",
            &[(908..944, MACHINE, "std::iter::empty::<usize>()")],
        ),
        warning("clippy::infinite_iter", 1091..1104, "infinite iteration detected", &[]),
        warning(
            "clippy::maybe_infinite_iter",
            1149..1182,
            "possible infinite iteration detected",
            &[],
        ),
        warning(
            "clippy::needless_for_each",
            1209..1250,
            "needless use of `for_each`",
            if native {
                &[]
            } else {
                &[(1209..1250, REVIEW, "for x in v.iter() {println!(\"{x}\");}")]
            },
        ),
    ]
}

pub(super) fn layout(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::large_const_arrays",
            18..50,
            "large array defined as const",
            &[(18..23, MACHINE, "static")],
        ),
        warning(
            "clippy::trailing_empty_array",
            77..110,
            "trailing zero-sized array in a struct which is not marked with a `repr` attribute",
            &[],
        ),
        warning(
            "clippy::large_enum_variant",
            146..184,
            "large size difference between variants",
            if native {
                &[]
            } else {
                &[(174..182, REVIEW, "Box<[u8;512]>")]
            },
        ),
        warning(
            "clippy::enum_clike_unportable_variant",
            217..234,
            "C-like enum variant discriminant is not portable to 32-bit targets",
            &[],
        ),
        warning(
            "clippy::boxed_local",
            299..300,
            "local variable doesn't need to be boxed here",
            &[],
        ),
        warning(
            "clippy::large_types_passed_by_value",
            329..334,
            "this argument (512 byte) is passed by value, but might be more efficient if passed by reference (limit: 128 byte)",
            &[(329..334, REVIEW, "&Large")],
        ),
        warning(
            "clippy::trivially_copy_pass_by_ref",
            359..362,
            "this argument (1 byte) is passed by reference, but would be more efficient if passed by value (limit: 8 byte)",
            if native { &[] } else { &[(359..362, UNSPECIFIED, "u8")] },
        ),
        warning(
            "clippy::unnecessary_box_returns",
            391..399,
            "boxed return of the sized type `u32`",
            if native { &[] } else { &[(391..399, UNSPECIFIED, "u32")] },
        ),
        warning(
            "clippy::large_unopt_stack_frames",
            416..421,
            "this function may allocate 49160 bytes on the stack",
            &[],
        ),
        warning(
            "clippy::large_stack_arrays",
            438..449,
            "allocating a local array larger than 1024 bytes",
            &[],
        ),
        warning(
            "clippy::size_of_in_element_count",
            606..634,
            "found a count of bytes instead of a count of elements of `T`",
            &[],
        ),
        warning(
            "clippy::default_union_representation",
            691..713,
            "this union has the default representation",
            &[],
        ),
        warning(
            "clippy::unnecessary_box_pin",
            792..811,
            "pinning a value with `Box::pin` when local pinning suffices",
            &[(792..800, MACHINE, "std::pin::pin!")],
        ),
    ]
}

pub(super) fn flow(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::main_recursion",
            52..56,
            "recursing into entrypoint `main`",
            &[],
        ),
        warning(
            "clippy::only_used_in_recursion",
            78..83,
            "parameter is only used in recursion",
            if native { &[] } else { &[(78..83, REVIEW, "_carry")] },
        ),
        warning(
            "clippy::only_used_in_recursion",
            140..141,
            "parameter is only used in recursion",
            if native { &[] } else { &[(140..141, REVIEW, "_n")] },
        ),
        warning(
            "clippy::missing_const_for_fn",
            165..188,
            "this could be a `const fn`",
            &[(165..165, MACHINE, "const ")],
        ),
        warning(
            "clippy::missing_const_for_fn",
            189..205,
            "this could be a `const fn`",
            &[(189..189, MACHINE, "const ")],
        ),
        warning(
            "clippy::missing_const_for_fn",
            206..226,
            "this could be a `const fn`",
            &[(206..206, MACHINE, "const ")],
        ),
        warning(
            "clippy::missing_const_for_fn",
            227..245,
            "this could be a `const fn`",
            &[(227..227, MACHINE, "const ")],
        ),
        warning(
            "clippy::debug_assert_with_mut_call",
            305..316,
            "do not call a function with mutable arguments inside of `debug_assert!`",
            &[],
        ),
        warning(
            "clippy::undocumented_may_panic_call",
            428..438,
            "call to a function that may panic is not documented with a `// Panic:` comment",
            &[],
        ),
        warning(
            "clippy::unit_return_expecting_ord",
            462..465,
            "this closure returns the unit type which also implements Ord",
            &[],
        ),
        warning(
            "clippy::diverging_sub_expression",
            2260..2324,
            "sub-expression diverges",
            &[],
        ),
        warning(
            "clippy::missing_const_for_thread_local",
            564..587,
            "initializer for `thread_local` value can be made `const`",
            &[(564..587, MACHINE, "const { std::cell::Cell::new(0) }")],
        ),
        warning(
            "clippy::self_only_used_in_recursion",
            626..630,
            "`self` is only used in recursion",
            &[],
        ),
        warning(
            "clippy::print_in_format_impl",
            753..769,
            "use of `println!` in `Display` impl",
            if native {
                &[]
            } else {
                &[(753..769, PLACEHOLDERS, "writeln!(f, ..)")]
            },
        ),
        warning(
            "clippy::recursive_format_impl",
            21923..21969,
            "using `self` as `Display` in `impl Display` will cause infinite recursion",
            &[],
        ),
        warning(
            "clippy::suspicious_arithmetic_impl",
            876..877,
            "suspicious use of `-` in `Add` impl",
            &[],
        ),
        warning(
            "clippy::suspicious_op_assign_impl",
            960..962,
            "suspicious use of `-` in `AddAssign` impl",
            &[],
        ),
        warning(
            "clippy::missing_const_for_fn",
            971..1012,
            "this could be a `const fn`",
            &[(971..971, MACHINE, "const ")],
        ),
        warning(
            "clippy::mixed_read_write_in_expression",
            999..1000,
            "unsequenced read of `a`",
            &[],
        ),
        warning(
            "clippy::unconditional_recursion",
            1055..1098,
            "function cannot return without recursing",
            &[],
        ),
        warning("clippy::single_call_fn", 42..60, "this function is only used once", &[]),
        warning(
            "clippy::single_call_fn",
            61..129,
            "this function is only used once",
            &[],
        ),
        warning(
            "clippy::single_call_fn",
            130..164,
            "this function is only used once",
            &[],
        ),
        warning(
            "clippy::single_call_fn",
            189..205,
            "this function is only used once",
            &[],
        ),
        warning(
            "clippy::single_call_fn",
            227..245,
            "this function is only used once",
            &[],
        ),
    ]
}

pub(super) fn borrows(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::declare_interior_mutable_const",
            94..98,
            "named constant with interior mutability",
            &[],
        ),
        warning(
            "clippy::redundant_clone",
            291..299,
            "redundant clone",
            &[(291..299, MACHINE, "")],
        ),
        warning(
            "clippy::assigning_clones",
            172..190,
            "assigning the result of `Clone::clone()` may be inefficient",
            if native {
                &[]
            } else {
                &[(172..190, UNSPECIFIED, "name.clone_from(other)")]
            },
        ),
        warning(
            "clippy::borrow_interior_mutable_const",
            202..206,
            "borrow of a named constant with interior mutability",
            &[],
        ),
        warning(
            "clippy::rc_clone_in_vec_init",
            224..251,
            "initializing a reference-counted pointer in `vec![elem; len]`",
            if native {
                &[]
            } else {
                &[
                    (
                        224..251,
                        PLACEHOLDERS,
                        "{\n        let mut v = Vec::with_capacity(4);\n        (0..4).for_each(|_| v.push(std::rc::Rc::new(..)));\n        v\n    }",
                    ),
                    (
                        224..251,
                        PLACEHOLDERS,
                        "{\n        let data = std::rc::Rc::new(..);\n        vec![data; 4]\n    }",
                    ),
                ]
            },
        ),
        warning(
            "clippy::coerce_container_to_any",
            373..375,
            "coercing `&std::boxed::Box<dyn std::any::Any>` to `&dyn Any`",
            if native { &[] } else { &[(373..375, REVIEW, "&*x")] },
        ),
        warning(
            "clippy::cloned_ref_to_slice_refs",
            386..402,
            "unnecessary use of `clone` to create a slice from a reference",
            &[(386..402, MACHINE, "std::slice::from_ref(other)")],
        ),
        warning(
            "clippy::needless_borrows_for_generic_args",
            417..419,
            "the borrowed expression implements the required traits",
            &[(417..419, MACHINE, "n")],
        ),
        warning(
            "clippy::toplevel_ref_arg",
            430..435,
            "`ref` on an entire `let` pattern is discouraged, take a reference with `&` instead",
            &[(426..438, MACHINE, "let r = &n;")],
        ),
        warning(
            "clippy::needless_pass_by_value",
            514..520,
            "this argument is passed by value, but not consumed in the function body",
            &[(514..520, UNSPECIFIED, "&str")],
        ),
        warning(
            "clippy::missing_asserts_for_indexing",
            637..642,
            "indexing into a slice multiple times without an `assert`",
            &[],
        ),
        warning("clippy::mutable_key_type", 723..773, "mutable key type", &[]),
        warning(
            "clippy::index_refutable_slice",
            820..825,
            "this binding can be a slice pattern to avoid indexing",
            if native {
                &[]
            } else {
                &[(820..825, REVIEW, "[slice_0, ..]"), (847..855, REVIEW, "slice_0")]
            },
        ),
        warning(
            "clippy::needless_pass_by_ref_mut",
            548..559,
            "this parameter is a mutable reference but is not used mutably",
            &[(549..553, UNSPECIFIED, "")],
        ),
    ]
}

pub(super) fn platform(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::inline_asm_x86_intel_syntax",
            177..185,
            "Intel x86 assembly syntax used",
            &[],
        ),
        warning(
            "clippy::inline_asm_x86_att_syntax",
            202..230,
            "AT&T x86 assembly syntax used",
            &[],
        ),
        warning(
            "clippy::inline_asm_x86_intel_syntax",
            247..288,
            "Intel x86 assembly syntax used",
            &[],
        ),
        warning(
            "clippy::undocumented_unsafe_blocks",
            168..188,
            "unsafe block missing a safety comment",
            &[],
        ),
        warning(
            "clippy::undocumented_unsafe_blocks",
            193..233,
            "unsafe block missing a safety comment",
            &[],
        ),
        warning(
            "clippy::undocumented_unsafe_blocks",
            238..291,
            "unsafe block missing a safety comment",
            &[],
        ),
        warning(
            "clippy::pointers_in_nomem_asm_block",
            263..272,
            "passing pointers to nomem asm block",
            &[],
        ),
        warning(
            "clippy::undocumented_unsafe_blocks",
            345..375,
            "unsafe block missing a safety comment",
            &[],
        ),
        warning(
            "clippy::multiple_unsafe_ops_per_block",
            345..375,
            "this `unsafe` block contains 2 unsafe operations, expected only one",
            &[],
        ),
        warning(
            "clippy::undocumented_unsafe_blocks",
            410..430,
            "unsafe block missing a safety comment",
            &[],
        ),
        warning(
            "clippy::unnecessary_safety_comment",
            563..573,
            "statement has unnecessary safety comment",
            &[],
        ),
        warning(
            "clippy::no_mangle_with_rust_abi",
            662..678,
            "`#[unsafe(no_mangle)]` set on a function with the default (`Rust`) ABI",
            if native {
                &[]
            } else {
                &[
                    (666..666, REVIEW, "extern \"C\" "),
                    (666..666, REVIEW, "extern \"Rust\" "),
                ]
            },
        ),
        warning(
            "clippy::from_raw_with_void_ptr",
            785..826,
            "creating a `Box` from a void raw pointer",
            &[],
        ),
        warning(
            "clippy::uninit_vec",
            1036..1079,
            "calling `set_len()` immediately after reserving a buffer creates uninitialized values",
            &[],
        ),
        warning(
            "clippy::nonnull_unchecked_on_box_ptr",
            896..946,
            "use of `NonNull::new_unchecked` with `Box::into_raw`",
            if native {
                &[]
            } else {
                &[(896..946, MACHINE, "Box::into_non_null(b)")]
            },
        ),
        warning(
            "clippy::swap_ptr_to_ref",
            999..1030,
            "call to `core::mem::swap` with a parameter derived from a raw pointer",
            if native {
                &[]
            } else {
                &[(999..1030, MACHINE, "core::ptr::swap(p, q)")]
            },
        ),
        warning(
            "clippy::mut_from_ref",
            1130..1137,
            "mutable borrow from immutable input(s)",
            &[],
        ),
        warning(
            "clippy::volatile_composites",
            1266..1292,
            "type `(u8, u8)` is not volatile-compatible",
            &[],
        ),
        warning(
            "clippy::undocumented_unsafe_blocks",
            1328..1360,
            "unsafe block missing a safety comment",
            &[],
        ),
        warning(
            "clippy::strlen_on_c_strings",
            1328..1360,
            "using `libc::strlen` on a `CStr` value",
            if native {
                &[]
            } else {
                &[(1328..1360, MACHINE, "s.count_bytes()")]
            },
        ),
        warning(
            "clippy::undocumented_unsafe_blocks",
            624..637,
            "unsafe block missing a safety comment",
            &[],
        ),
        warning(
            "clippy::uninhabited_references",
            1409..1442,
            "dereferencing a reference to an uninhabited type would be undefined behavior",
            &[],
        ),
        warning(
            "clippy::macro_metavars_in_unsafe",
            624..637,
            "this macro expands metavariables in an unsafe block",
            &[],
        ),
    ]
}

pub(super) fn external(_native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::invalid_regex",
            164..165,
            "regex syntax error: unclosed character class",
            &[],
        ),
        warning("clippy::trivial_regex", 190..196, "trivial regex", &[]),
        warning(
            "clippy::regex_creation_in_loops",
            257..267,
            "compiling a regex in a loop",
            &[],
        ),
        warning(
            "clippy::serde_api_misuse",
            441..513,
            "you should not implement `visit_string` without also implementing `visit_str`",
            &[],
        ),
        warning(
            "clippy::unsafe_derive_deserialize",
            533..558,
            "you are deriving `serde::Deserialize` on a type that has methods using `unsafe`",
            &[],
        ),
    ]
}

pub(super) fn standard(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::manual_is_ascii_check",
            249..270,
            "manual check for common ascii range",
            &[(249..270, MACHINE, "c.is_ascii_lowercase()")],
        ),
        warning(
            "clippy::manual_strip",
            354..361,
            "stripping a prefix manually",
            if native {
                &[]
            } else {
                &[
                    (
                        324..347,
                        PLACEHOLDERS,
                        "if let Some(<stripped>) = s.strip_prefix(\"pre\") ",
                    ),
                    (354..361, PLACEHOLDERS, "<stripped>"),
                ]
            },
        ),
        warning(
            "clippy::pathbuf_init_then_push",
            417..478,
            "calls to `push` immediately after creation",
            if native {
                &[]
            } else {
                &[(417..478, PLACEHOLDERS, "let mut path = PathBuf::from(\"dir\");")]
            },
        ),
        warning(
            "clippy::manual_instant_elapsed",
            515..534,
            "manual implementation of `Instant::elapsed`",
            &[(515..534, MACHINE, "then.elapsed()")],
        ),
        warning(
            "clippy::unchecked_time_subtraction",
            546..573,
            "unchecked subtraction of a `Duration`",
            &[(546..573, MACHINE, "then.checked_sub(Duration::from_secs(1)).unwrap()")],
        ),
        warning("clippy::unused_io_amount", 998..1028, "read amount is not handled", &[]),
        warning(
            "clippy::unused_io_amount",
            1034..1062,
            "written amount is not handled",
            &[],
        ),
        warning(
            "clippy::read_zero_byte_vec",
            998..1019,
            "reading zero byte data to `Vec`",
            if native {
                &[]
            } else {
                &[(998..998, REVIEW, "bytes.resize(32, 0);\n    ")]
            },
        ),
        warning(
            "clippy::non_octal_unix_permissions",
            766..769,
            "using a non-octal value to set unix file permissions",
            &[(766..769, MACHINE, "0o644")],
        ),
        warning(
            "clippy::permissions_set_readonly_false",
            799..820,
            "call to `set_readonly` with argument `false`",
            &[],
        ),
        warning(
            "clippy::bufreader_stdin",
            832..873,
            "wrapping already buffered `Stdin` into a `BufReader`",
            &[(832..873, REVIEW, "std::io::stdin().lock()")],
        ),
        warning(
            "clippy::ineffective_open_options",
            912..924,
            "unnecessary use of `.write(true)` because there is `.append(true)`",
            &[(912..924, MACHINE, "")],
        ),
        warning(
            "clippy::explicit_write",
            1106..1147,
            "use of `writeln!(stdout(), ...).unwrap()`",
            &[(1106..1147, MACHINE, "println!(\"hi\")")],
        ),
        warning(
            "clippy::zombie_processes",
            1153..1207,
            "spawned process is never `wait()`ed on",
            if native {
                &[]
            } else {
                &[(1207..1207, REVIEW, ".wait()")]
            },
        ),
        warning(
            "clippy::duration_suboptimal_units",
            1329..1354,
            "constructing a `Duration` using a smaller unit when a larger unit would be more readable",
            &[(1339..1348, MACHINE, "from_mins"), (1349..1353, MACHINE, "100")],
        ),
        warning(
            "clippy::manual_main_separator_str",
            1372..1410,
            "taking a reference on `std::path::MAIN_SEPARATOR` conversion to `String`",
            &[(1372..1410, MACHINE, "std::path::MAIN_SEPARATOR_STR")],
        ),
        warning(
            "clippy::manual_pattern_char_comparison",
            1433..1456,
            "this manual char comparison can be written more succinctly",
            &[(1433..1456, MACHINE, "['a', 'b']")],
        ),
        warning(
            "clippy::manual_take",
            1469..1504,
            "manual implementation of `mem::take`",
            &[(1469..1504, MACHINE, "std::mem::take(&mut flag)")],
        ),
        warning(
            "clippy::non_std_lazy_statics",
            144..165,
            "this type has been superseded by `LazyLock` in the standard library",
            if native {
                &[]
            } else {
                &[
                    (144..165, MACHINE, "std::sync::LazyLock"),
                    (174..200, MACHINE, "std::sync::LazyLock::new"),
                ]
            },
        ),
    ]
}

pub(super) fn macros(_native: bool) -> Vec<Finding> {
    vec![warning(
        "clippy::macro_use_imports",
        34..46,
        "`macro_use` attributes are no longer needed in the Rust 2018 edition",
        &[(34..46, REVIEW, "use std::{panic, print};")],
    )]
}
