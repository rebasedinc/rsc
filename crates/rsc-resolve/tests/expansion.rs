//! Whole-crate controls for the local expansion and import fixed point.
use rsc_resolve::{
    Crate, Input, Named, Visibility,
    expand::{Contribution, Error, Expanded, Traced},
};
use rsc_syntax::{Edition, NodeKind as N};

fn input(edition: Edition) -> Input<'static> {
    Input {
        edition,
        crates: &[],
        cfg: &|_, _| Some(false),
    }
}

fn expand(source: &str, edition: Edition) -> Traced<'_> {
    Traced::read("test", "lib.rs", input(edition), |_| Some(source.as_bytes()), || false).expect("bounded crate")
}

/// The matcher must commit before transcription. Falling back hides ambiguity or a repetition error.
#[test]
fn strict_errors() {
    for (source, error) in [
        (
            "macro_rules! a { ($($i:ident)* $j:ident)=>{} } a!(x);",
            Error::Ambiguous,
        ),
        (
            "macro_rules! a { ($($i:ident),*; $($j:ident),*)=>{$(fn $i(){ $j(); })*}; ($($t:tt)*)=>{} } a!(x,y;z);",
            Error::Repetition,
        ),
        ("macro_rules! a { ($x:expr x)=>{} } a!(1 x);", Error::Definition),
        ("macro_rules! m {($($e:vis)*)=>{};} m!();", Error::Definition),
        ("macro_rules! m {()= >{};} m!();", Error::Definition),
        (
            "macro_rules! a { ($($x:tt)*)=>{${count($x)}} } a!(x);",
            Error::Feature("macro_metavar_expr"),
        ),
        (
            "#![recursion_limit=\"3\"] macro_rules! a { ()=>{a!();} } a!();",
            Error::Recursion(3),
        ),
    ] {
        let view = expand(source, Edition::E2024);
        assert_eq!(view.gaps().first().map(|g| &g.reason), Some(&error), "{source}");
    }
}

/// Item macros have path scope. The short form has one arm. Only the long form takes commas.
#[test]
fn declaration_forms() {
    let source = r"
        #![feature(decl_macro)]
        extern crate self as lib;
        mod sub {
            use super::take as read;
            const V:u8=read!(b);
            const W:u8=lib::wrap!(3);
        }
        macro take { [a] => (1), [b] => [7], }
        pub macro wrap($v:expr) { $v }
        macro_rules! take { (b)=>{13} }
        const X:u8=take!(b);
    ";
    let view = expand(source, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    let calls = view.calls();
    assert_eq!(calls.len(), 3);
    for (call, (name, arm, definition)) in calls.iter().zip([
        ("read", 1, "macro take"),
        ("lib::wrap", 0, "pub macro wrap"),
        ("take", 0, "macro_rules! take"),
    ]) {
        assert_eq!((call.name.as_str(), call.arm), (name, Some(arm)));
        assert_eq!(
            call.definition.as_ref().expect("definition").range.start,
            source.find(definition).expect("source")
        );
    }
    assert_eq!(source.get(calls[1].captures[0].inputs[0].range.clone()), Some("3"));
}

/// A missing gate, an invalid definition and a rejected argument have different causes.
#[test]
fn declaration_errors() {
    for (source, reason) in [
        ("macro m(){} m!();", Error::Feature("decl_macro")),
        ("#![feature(decl_macro)] macro m{} m!();", Error::Definition),
        ("#![feature(decl_macro)] macro m{()=>{};} m!();", Error::Definition),
        ("macro_rules! m{()=>{},} m!();", Error::Definition),
        ("#![feature(decl_macro)] macro m(a){} m!(b);", Error::NoMatch),
        (
            "#![feature(decl_macro)] macro m(){} mod sub{m!();}",
            Error::Unresolved("m".into()),
        ),
        (
            "#![feature(decl_macro)] mod sub{macro m(){}} sub::m!();",
            Error::Private("sub::m".into()),
        ),
    ] {
        let view = expand(source, Edition::E2024);
        assert_eq!(view.gaps().first().map(|g| &g.reason), Some(&reason), "{source}");
        assert!(view.calls().is_empty());
    }
}

/// Only a transparent template sees the local that shadows the one at the declaration.
#[test]
fn declaration_locals() {
    for mode in ["opaque", "semiopaque", "transparent"] {
        let source = format!(
            r#"
            #![feature(decl_macro,rustc_attrs)]
            fn f()->u8 {{
                let n=7;
                #[rustc_macro_transparency="{mode}"] macro m(){{n}}
                let n=13;
                m!()
            }}
        "#
        );
        let view = expand(&source, Edition::E2024);
        assert_eq!(view.gaps(), &[]);
        let facts = view.facts();
        let text = str::from_utf8(facts.files().next().expect("file").1.source()).expect("text");
        let usage = text.rfind('n').expect("use");
        assert!(facts.local_visible(0, text.find("n=7").expect("first"), usage));
        assert_eq!(
            facts.local_visible(0, text.find("n=13").expect("second"), usage),
            mode == "transparent"
        );
        assert_eq!(view.origin("lib.rs", usage).expect("template").step.call, 0);
    }
}

/// Only the declaring expansion can see a generated name. A captured name belongs to the caller.
#[test]
fn declaration_names() {
    let source = r"
        #![feature(decl_macro)]
        macro h(){13}
        macro build($name:ident) {
            macro h(){7}
            macro hidden(){}
            macro_rules! also_hidden {()=>{}}
            macro $name(){}
            const V:u8=h!();
        }
        build!(shown);
        const W:u8=h!();
        shown!();
        hidden!();
        also_hidden!();
    ";
    let view = expand(source, Edition::E2024);
    let gaps = view.gaps().iter().map(|g| g.name.as_str()).collect::<Vec<_>>();
    assert_eq!(gaps, ["hidden", "also_hidden"]);
    let helpers = view
        .calls()
        .iter()
        .filter(|c| c.name == "h")
        .map(|c| {
            let def = c.definition.as_ref().expect("helper");
            (c.parent, source.get(def.range.clone()).expect("declaration"))
        })
        .collect::<Vec<_>>();
    assert_eq!(helpers, [(Some(0), "macro h(){7}"), (None, "macro h(){13}")]);
}

/// A field path can cross forwarded expression boundaries. Written parentheses remain invalid.
#[test]
fn captured_fields() {
    for (fields, valid) in [
        ("inner.0", true),
        ("inner.0.0", true),
        ("(inner.0)", false),
        ("inner+1", false),
    ] {
        let source = format!(
            r"
            #![feature(decl_macro,internal_syntax,forced_keywords,core_intrinsics)]
            macro off($t:ty,$f:expr) {{const {{k#offset_of($t,$f)}}}}
            macro relay($f:expr) {{off!(Outer,$f)}}
            const V:usize=relay!({fields});
        "
        );
        let view = expand(&source, Edition::E2024);
        assert_eq!(view.gaps().is_empty(), valid, "{fields} {:?}", view.gaps());
        if valid {
            assert_eq!(view.calls().len(), 2);
            assert_eq!(view.uses("lib.rs", 0, source.rfind("inner").expect("field")).count(), 1);
        } else {
            assert!(matches!(view.gaps()[0].reason, Error::Syntax(_)));
        }
    }
}

/// A pattern type takes a pattern or `!null`, as in `NonZero` and `NonNull` of the pinned `core`.
/// Only the output of the library macro holds this syntax, so an error there blames valid source.
#[test]
fn pattern_types() {
    for (pattern, valid) in [
        ("1..", true),
        ("..0 | 1..", true),
        ("!null", true),
        ("!zero", false),
        ("!", false),
    ] {
        let source = format!(
            "#![feature(decl_macro,internal_syntax,forced_keywords,pattern_types)]
            macro ranged($($t:tt)*) {{ k#pattern_type($($t)*) }}
            pub struct S(ranged!(u32 is {pattern}));"
        );
        let view = expand(&source, Edition::E2024);
        assert_eq!(view.gaps().is_empty(), valid, "{pattern} {:?}", view.gaps());
    }
}

/// An ignored capture drives repetition without emitting its spelling or an editable copy.
#[test]
fn ignored_captures() {
    let source = r"
        #![feature(decl_macro,macro_metavar_expr)]
        macro m($($a:ident),*) { [$(${ignore($a)} 7,)*] }
        const V:[u8;2]=m!(red,blue);
        const EMPTY:[u8;0]=m!();
    ";
    let view = expand(source, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    assert_eq!(view.calls()[0].captures.len(), 2);
    assert_eq!(view.uses("lib.rs", 0, source.find("red").expect("argument")).count(), 0);
    let copies = view
        .occurrences("lib.rs")
        .filter(|o| source.get(o.span.range.clone()) == Some("7"))
        .map(|o| o.step.repetition.clone())
        .collect::<Vec<_>>();
    assert_eq!(copies, [vec![0], vec![1]]);
    let disabled = source.replace(",macro_metavar_expr", "");
    let view = expand(&disabled, Edition::E2024);
    assert_eq!(view.gaps()[0].reason, Error::Feature("macro_metavar_expr"));
}

/// Each count uses the remaining capture tree. The current row determines the inner index and length.
#[test]
fn repetition_values() {
    let source = r"
        #![feature(macro_metavar_expr)]
        macro_rules! rows {
            ($($($x:ident),*;)*) => {
                (${count($x)}, ${count($x,1)}, $((${count($x)}, $(
                    ${ignore($x)} (${index()}, ${index(1)}, ${len()}, ${len(0x1)}),
                )*),)*)
            }
        }
        macro_rules! groups {
            ($($($($x:ident),*;)* @)*) => { (${count($x)}, ${count($x,1)}) }
        }
        fn f() {
            let _ = rows!(a,b;;c,d,e;);
            let _ = groups!(@a,b;c;d;e;@);
            let _ = groups!(;@a,b;c;d;e;@);
        }
    ";
    let view = expand(source, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    let facts = view.facts();
    let text = facts.files().next().expect("file").1.source();
    let values = view
        .occurrences("lib.rs")
        .filter(|o| source.get(o.span.range.clone()).is_some_and(|s| s.starts_with("${")))
        .map(|o| {
            assert_eq!(o.span.context, o.step.call + 1);
            assert_eq!(o.step.contribution, Contribution::Definition);
            str::from_utf8(&text[o.range]).expect("number")
        })
        .collect::<Vec<_>>();
    assert_eq!(
        values,
        [
            "5", "3", "2", "0", "0", "2", "3", "1", "0", "2", "3", "0", "3", "0", "2", "3", "3", "1", "2", "3", "3",
            "2", "2", "3", "3", "4", "2", "5", "5",
        ]
    );
}

/// A generated number is a literal token. A skipped row cannot fail a runtime depth check.
#[test]
fn repetition_tokens() {
    let source = r"
        #![feature(macro_metavar_expr)]
        macro_rules! pick { (2)=>{9}; ($x:expr)=>{13} }
        macro_rules! len { ($($x:ident),*)=>{pick!(${count($x)})} }
        macro_rules! empty { ($($x:ident),*)=>{[$(${ignore($x)} ${index(1)}),*]} }
        const N:u8=len!(x,y);
        const V:[u8;0]=empty!();
    ";
    let view = expand(source, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    assert_eq!(
        view.calls().iter().find(|c| c.name == "pick").expect("literal").arm,
        Some(0)
    );
}

/// The gates are independent. A bad expression must not select a later arm or emit partial output.
#[test]
fn metavar_errors() {
    for (body, reason) in [
        ("${index()}", Error::Repetition),
        ("${count($x,1)}", Error::Repetition),
        ("$(${count($x)})*", Error::Repetition),
        ("$(${len()})*", Error::Repetition),
        ("$(${ignore($x)} ${len(1)})*", Error::Repetition),
        ("${count($x,)}", Error::Definition),
        ("${index(0usize)}", Error::Definition),
        ("${count($y)}", Error::Definition),
        ("${concat(a,b)}", Error::Feature("macro_metavar_expr_concat")),
    ] {
        let src = format!(
            "#![feature(macro_metavar_expr)] macro_rules! m {{ ($($x:ident),*)=>{{{body}}};(a)=>{{7}} }} const V:u8=m!(a);"
        );
        let view = expand(&src, Edition::E2024);
        assert_eq!(view.gaps().first().map(|g| &g.reason), Some(&reason), "{body}");
        assert!(view.calls().is_empty());
    }
    for (spec, value, parts) in [
        ("ident", "a", "$x"),
        ("ident", "a", "$x,_x,"),
        ("ident", "a", "$x,0"),
        ("ident", "a", "r#fn,$x"),
        ("ident", "r#type", "get_,$x"),
        ("expr", "a", "get_,$x"),
        ("literal", "3u8", "x,$x"),
        ("tt", "3", "x,$x"),
        ("literal", "3", "$x,_x"),
        ("literal", "true", "x,$x"),
    ] {
        let src = format!(
            "#![feature(macro_metavar_expr_concat)] macro_rules! m {{ ($x:{spec})=>{{${{concat({parts})}}}} }} fn f(){{m!({value});}}"
        );
        let view = expand(&src, Edition::E2024);
        assert_eq!(
            view.gaps().first().map(|g| &g.reason),
            Some(&Error::Definition),
            "{src}"
        );
        assert!(view.calls().is_empty());
    }
}

/// A combined name observes only its own operands, including through a second macro and a spelling read.
#[test]
fn concatenated_names() {
    let source = r#"
        #![feature(macro_metavar_expr_concat)]
        macro_rules! label { ($n:ident)=>{stringify!(${concat($n, "_tail")})} }
        macro_rules! names { ($($x:ident),*)=>{[$(label!(${concat(get_, $x)})),*]} }
        macro_rules! keyword { ($n:literal)=>{(stringify!(${concat(s,truct)}), stringify!(${concat(b,$n)}), stringify!(${concat("",_)}))} }
        fn f() { let _=names!(red,blue); let _=keyword!(0xfe); }
    "#;
    let view = expand(source, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    let facts = view.facts();
    let text = facts.files().next().expect("file").1.source();
    for (input, expected) in [
        ("red", "get_red_tail"),
        ("blue", "get_blue_tail"),
        ("0xfe", "b0xfe"),
        ("s,truct", "r#struct"),
        ("\"\",_", "_"),
    ] {
        let mut uses = view.uses("lib.rs", 0, source.find(input).expect("argument"));
        let o = uses.next().expect("spelling");
        assert_eq!(o.step.contribution, Contribution::Combined);
        assert_eq!(&text[o.range], format!("{expected:?}").as_bytes());
        assert!(uses.next().is_none());
    }
}

/// A leading `const` qualifies both declarations. Treating it as the item kind leaks methods into the module.
#[test]
fn const_members() {
    let source = r"
        #![feature(const_trait_impl)]
        struct A;
        const trait F { fn value(&self) -> u8; }
        macro_rules! pass { ($item:item) => {$item} }
        pass!{const impl F for A { fn value(&self) -> u8 {7} }}
    ";
    let view = expand(source, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    let facts = view.facts();
    let tree = facts.files().next().expect("file").1;
    let owners = tree
        .root()
        .descendants()
        .filter(|item| item.kind() == N::Item && item.text().starts_with(b"fn value"))
        .map(|item| facts.item(0, item).expect("method").owner)
        .collect::<Vec<_>>();
    assert_eq!(owners, [rsc_resolve::Owner::Trait; 2]);
}

/// A negative impl needs its gate only if expansion and configuration keep it. Invalid syntax always fails.
#[test]
fn captured_negative_impl() {
    for body in ["", "#[cfg(any())] $i", "skip!{$i}", "$i", "fn nested(){$i}"] {
        let src = format!(
            "trait F {{}} struct A; macro_rules! skip {{ ($x:item)=>{{}} }} macro_rules! m {{ ($i:item)=>{{{body}}} }} m!{{impl !F for A {{}}}}"
        );
        let view = expand(&src, Edition::E2024);
        assert_eq!(view.calls().first().expect("capture").arm, Some(0));
        if matches!(body, "$i" | "fn nested(){$i}") {
            let gap = view.gaps().first().expect("active impl");
            assert_eq!(gap.reason, Error::Feature("negative_impls"));
            assert_eq!(
                gap.site.as_ref().expect("origin").range.start,
                src.find("!F").expect("negation")
            );
        } else {
            assert_eq!(view.gaps(), &[]);
        }
    }
    let invalid = "macro_rules! m { ($i:item)=>{} } m!{impl !F for {}}";
    let view = expand(invalid, Edition::E2024);
    assert!(matches!(
        view.gaps()[0].reason,
        Error::Fragment(_, _, rsc_syntax::ParseError::Expected(_))
    ));
}

/// The pin takes a captured block as a complete statement and arm, and a captured value as a constant argument.
/// A captured call still needs its semicolon.
#[test]
fn captured_expression_places() {
    for (body, len, complete) in [
        ("{ g() }", "16", true),
        ("if v > 0 { g() }", "{ 8 + 8 }", true),
        ("g()", "16", false),
        ("{ g }()", "16", false),
    ] {
        let source = format!(
            "macro_rules! m {{ ($body:expr, $len:expr) => {{ fn f(v: u8) -> A<$len> {{
                $body match v {{ 0 => $body _ => {{}} }} A::<$len>
            }} }} }} m!({body}, {len});"
        );
        let view = expand(&source, Edition::E2024);
        let error = Error::Syntax(rsc_syntax::ParseError::Expected("semicolon"));
        let want = (!complete).then_some(&error);
        assert_eq!(view.gaps().first().map(|g| &g.reason), want, "{body}");
    }
}

/// A forwarded expression is opaque. Old fragment rules must not accept newer syntax.
#[test]
fn forwarding_and_editions() {
    let source = "macro_rules! inner { (3)=>{fn wrong(){}}; ($e:expr)=>{fn good(){}} } macro_rules! pass { ($e:expr)=>{inner!($e);} } pass!(3);";
    let view = expand(source, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    assert_eq!(view.calls()[1].arm, Some(1));
    for (spec, arg, old, new, arm) in [
        ("expr", "const { 2 }", Edition::E2021, Edition::E2024, 0),
        ("expr_2021", "_", Edition::E2021, Edition::E2024, 1),
        ("pat", "A | B", Edition::E2018, Edition::E2021, 0),
        ("pat_param", "A | B", Edition::E2018, Edition::E2021, 1),
    ] {
        let s = format!("macro_rules! m {{ ($e:{spec})=>{{}}; ($($t:tt)*)=>{{}} }} m!({arg});");
        for (edition, want) in [(old, 1), (new, arm)] {
            let view = expand(&s, edition);
            assert_eq!(view.gaps(), &[], "{s}");
            assert_eq!(view.calls()[0].arm, Some(want), "{s}");
        }
    }
}

/// An import can precede its producer. Resolving it once leaves the exported macro inaccessible.
#[test]
fn generated_import() {
    let s = r#"
        #[macro_export] macro_rules! make { ($v:vis $n:ident)=>{$v fn $n(){}} }
        macro_rules! alias { ()=>{use crate::make as later;} }
        later!(found);
        alias!();
    "#;
    let view = expand(s, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    let facts = view.facts();
    let found = facts
        .files()
        .next()
        .expect("root")
        .1
        .root()
        .child_nodes()
        .find(|i| i.text().starts_with(b"fn"))
        .expect("generated function");
    assert_eq!(facts.item(0, found).expect("found").nominal, Visibility::Restricted(0));
}

/// Cancellation must discard a pending replacement. The next view must see the original source.
#[test]
fn cancelled() {
    let source = "macro_rules! m {()=>{fn f(){}}} m!();";
    let count = std::cell::Cell::new(0);
    let result = Traced::read(
        "test",
        "lib.rs",
        input(Edition::E2024),
        |_| Some(source.as_bytes()),
        || {
            count.set(count.get() + 1);
            count.get() > 1
        },
    );
    assert!(matches!(result, Err(Error::Cancelled)));
    assert_eq!(expand(source, Edition::E2024).calls()[0].name, "m");
}

const UNICODE: &str = r#"
macro_rules! properties {
    ($module:ident, $table:ident, [$($prop:ident,)*]) => {
        mod $module;
        $(pub fn $prop(c: char) -> bool { self::$module::$prop == c })*
        pub static $table: &[&str] = &[$(stringify!($prop),)*];
    };
}
macro_rules! unicode {
    ($(mod $m:ident; static $t:ident = [$($p:ident,)*];)*) => {
        $(properties!($m,$t,[$($p,)*]);)*
    };
    ($(mod $m:ident; static $t:ident = [$(($n:tt,$p:ident),)*];)*) => {
        $(properties!($m,$t,[$($p,)*]);)*
    };
}
unicode! { mod binary; static BINARY_PROPERTY_NAMES = [ALPHABETIC,]; }
unicode! { mod category; static CATEGORY_PROPERTY_NAMES = [("Cased_Letter",CASED_LETTER),];
           mod script; static SCRIPT_PROPERTY_NAMES = [("Adlam",ADLAM),]; }
"#;

/// Generated modules must open the right file. A missing file must never retain its old binding.
#[test]
fn generated_modules() {
    for present in [true, false, true] {
        let sources = [
            ("lib.rs", UNICODE),
            ("binary.rs", "pub const ALPHABETIC: char = 'a';"),
            ("category.rs", "pub const CASED_LETTER: char = 'A';"),
            ("script.rs", "pub const ADLAM: char = 'x';"),
        ];
        let view = Traced::read(
            "pest",
            "lib.rs",
            input(Edition::E2024),
            |path| {
                if path == "binary.rs" && !present {
                    return None;
                }
                sources.iter().find(|(p, _)| *p == path).map(|(_, s)| s.as_bytes())
            },
            || false,
        )
        .expect("bounded crate");
        if present {
            assert_eq!(view.gaps(), &[]);
        } else {
            assert!(
                view.gaps()
                    .iter()
                    .any(|g| g.reason == Error::Missing("binary.rs".into()))
            );
        }
        let facts = view.facts();
        let root = facts.files().next().expect("root").1.root();
        assert_eq!(
            view.calls()
                .iter()
                .filter(|c| c.name == "unicode")
                .map(|c| c.arm)
                .collect::<Vec<_>>(),
            [Some(0), Some(1)]
        );
        for (module, prop, table) in [
            ("binary", "ALPHABETIC", "BINARY_PROPERTY_NAMES"),
            ("category", "CASED_LETTER", "CATEGORY_PROPERTY_NAMES"),
            ("script", "ADLAM", "SCRIPT_PROPERTY_NAMES"),
        ] {
            let item = |word: &str| {
                root.child_nodes()
                    .find(|n| {
                        n.kind() == N::Item
                            && n.tokens().any(|(_, r)| &n.source()[r] == word.as_bytes())
                            && facts.item(0, *n).is_some()
                    })
                    .expect("generated item")
            };
            let function = item(prop);
            let names = item(table);
            assert_eq!(facts.item(0, function).expect("function").nominal, Visibility::Public);
            let export = facts.exports(0).find(|(name, _)| *name == table);
            assert_eq!(export, Some((table, Named::Local(0, names.range().start))));
            assert_eq!(
                facts.item(0, item(module)).expect("module").nominal,
                Visibility::Restricted(0)
            );
            let target = facts.files().position(|(path, _)| path == format!("{module}.rs"));
            let reference = function
                .descendants()
                .find(|n| n.kind() == N::Path && n.text().starts_with(b"self"))
                .expect("generated reference");
            let parts = reference
                .tokens()
                .filter(|(k, _)| matches!(k, rsc_syntax::Kind::Keyword | rsc_syntax::Kind::Ident))
                .map(|(_, r)| std::str::from_utf8(&reference.source()[r]).expect("segment"))
                .collect::<Vec<_>>();
            assert_eq!(parts, ["self", module, prop]);
            let found = facts.named(0, function.range().start, &parts, true);
            assert_eq!(found, target.map(|f| Named::Local(f, 0)));
            assert_eq!(target.is_some(), present || module != "binary");
            assert_eq!(
                names.literals().map(|l| l.text()).collect::<Vec<_>>(),
                [format!("\"{prop}\"").as_bytes()]
            );
        }
    }
}

/// A shifted call keeps its key. A duplicate or changed import must never carry an old binding.
#[test]
fn revisions() {
    let base = r#"
        mod a { macro_rules! make {()=>{fn old(){}}} pub(crate) use make; }
        mod b { macro_rules! make {()=>{fn new(){}}} pub(crate) use make; }
        use a::make;
        make!();
        fn caller(){ old(); }
    "#;
    let original = expand(base, Edition::E2024);
    assert_eq!(original.gaps(), &[]);
    let call = &original.calls()[0];
    let key = call.anchor.as_ref().expect("unique");
    let anchor = |view: &Traced<'_>| {
        let facts = view.facts();
        let root = facts.files().next().expect("root").1;
        let caller = root
            .root()
            .child_nodes()
            .find(|n| n.text().starts_with(b"fn caller"))
            .expect("caller");
        (
            facts.definition_anchor(0, caller.range().start).expect("definition"),
            facts.named(0, caller.range().start, &["old"], true),
            facts.named(0, caller.range().start, &["new"], true),
        )
    };
    let first = anchor(&original);
    assert!(matches!(first.1, Some(Named::Local(0, _))));
    for source in [
        format!("\n\n{base}"),
        base.replace("old();", "old(); old();"),
        base.replace("use a::make", "use b::make"),
        base.replace("use a::make;", "use a::make; macro_rules! make {()=>{fn new(){}}}"),
        base.replace("fn old()", "fn new()"),
    ] {
        let revised = original
            .revised("lib.rs", source.as_bytes(), || false)
            .expect("revision");
        let fresh = expand(&source, Edition::E2024);
        assert_eq!(revised.gaps(), &[]);
        assert_eq!(anchor(&revised), anchor(&fresh));
        assert_eq!(revised.calls()[0].anchor.as_ref(), Some(key));
        let (definition, old, new) = anchor(&revised);
        assert_eq!(first.0, definition);
        if source.starts_with("\n\n") {
            assert_eq!(revised.calls()[0].site.range.start, call.site.range.start + 2);
        } else if !source.contains("old(); old();") {
            assert_eq!(old, Some(Named::Free));
            assert!(matches!(new, Some(Named::Local(0, _))));
        }
    }
    let duplicate = base.replace("make!();", "make!(); make!();");
    let siblings = expand(&duplicate, Edition::E2024);
    assert_eq!(
        siblings.calls().iter().map(|c| &c.anchor).collect::<Vec<_>>(),
        [&None, &None]
    );
    assert_eq!(anchor(&original), first);
}

/// A generated macro can conflict with an earlier definition. Choosing either loses rustc error E0659.
#[test]
fn generated_shadow() {
    for ambiguous in [
        "macro_rules! m {()=>{fn old(){}}} macro_rules! install {()=>{macro_rules! m {()=>{fn new(){}}}}} install!(); m!();",
        "macro_rules! m {()=>{fn old(){}}} macro_rules! install {()=>{emit!();}} macro_rules! emit {()=>{macro_rules! m {()=>{fn new(){}}}}} install!(); m!();",
        "macro_rules! m {()=>{fn old(){}}} macro_rules! emit {($($t:tt)*)=>{$($t)*}} macro_rules! install {()=>{emit!{macro_rules! m {()=>{fn new(){}}}}}} install!(); m!();",
        "macro_rules! m {()=>{fn old(){}}} macro_rules! emit {()=>{macro_rules! m {()=>{fn new(){}}}}} macro_rules! route {()=>{emit!();}} macro_rules! install {()=>{route!();}} install!(); m!();",
    ] {
        let view = expand(ambiguous, Edition::E2024);
        assert_eq!(view.gaps()[0].reason, Error::Ambiguous);
        assert_eq!(view.gaps()[0].name, "m");
    }
    let src = "macro_rules! install {()=>{macro_rules! m {()=>{fn old(){}}}}} install!(); macro_rules! m {()=>{fn new(){}}} m!(); fn user(){new()}";
    let view = expand(src, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    let facts = view.facts();
    let user = facts
        .files()
        .next()
        .expect("root")
        .1
        .root()
        .child_nodes()
        .last()
        .expect("user");
    assert_eq!(facts.named(0, user.range().start, &["old"], true), Some(Named::Free));
    assert!(matches!(
        facts.named(0, user.range().start, &["new"], true),
        Some(Named::Local(0, _))
    ));
}

/// An exponential transcription must hit the output budget independently of Rust's recursion limit.
#[test]
fn resource_limit() {
    let src = b"macro_rules! grow { ($($i:ident)*)=>{grow!($($i)* $($i)*);} } grow!(x);";
    let result = Traced::read("test", "lib.rs", input(Edition::E2021), |_| Some(src), || false);
    assert!(matches!(result, Err(Error::Limit)));
}

/// Unavailable host reads and unknown configuration must leave gaps. A false branch cannot add its declaration.
#[test]
fn coverage() {
    let source =
        b"#[cfg(unknown)] mod maybe; #[cfg(off)] mod removed; fn f(){ let _=include_str!(\"missing\"); external!(); }";
    let mut options = input(Edition::E2024);
    options.cfg = &|key, _| (key != "unknown").then_some(false);
    let view = Traced::read(
        "test",
        "lib.rs",
        options,
        |path| (path == "lib.rs").then_some(source.as_slice()),
        || false,
    )
    .expect("bounded");
    assert_eq!(
        view.gaps().iter().map(|g| g.reason.clone()).collect::<Vec<_>>(),
        [
            Error::Unsupported("include_str".into()),
            Error::Unresolved("external".into()),
            Error::Configuration
        ]
    );
    assert_eq!(view.facts().partial(), Some("cfg"));
}

/// Contract: the `path` attribute of an inline module starts at the directory of its file, also in a file that is no
/// `mod.rs`. Defect: each item below such a module is missing, as in the generated code of `opentelemetry-proto`.
#[test]
fn inline_modules_with_a_path() {
    let load = |path: &str| {
        let text = match path {
            "src/lib.rs" => "mod plain;",
            "src/plain.rs" => {
                r#"#[path = "made"] mod a { #[path = ""] mod b { #[path = "one.rs"] mod c; mod d; } } mod e { mod f; }"#
            }
            "src/made/one.rs" | "src/made/d.rs" | "src/plain/e/f.rs" => "fn right() {}",
            _ => return None,
        };
        Some(text.as_bytes())
    };
    let facts = Crate::read("src/lib.rs", &input(Edition::E2024), &mut { load });
    let files: Vec<_> = facts.files().skip(2).map(|(path, _)| path).collect();
    assert_eq!(files, ["src/made/one.rs", "src/made/d.rs", "src/plain/e/f.rs"]);
}

/// Contract: `include!` adds the source of a file, and each token keeps its place there. The path starts at the file of
/// the outermost call, or at `$OUT_DIR` for a file of the build script. A module of that file has its own file beside it.
/// Defect: the crate lacks the items of a generated file, or it has those of another one.
#[test]
fn included_files() {
    let load = |path: &str| {
        let text = match path {
            "src/lib.rs" => {
                r#"
                #[macro_use] mod sub;
                add!("near.rs");
                include!(concat!(env!("OUT_DIR"), concat!("/", "made.rs")));
                const VALUE: u8 = include!("value.rs");
                include!("deep/all.rs");
                "#
            }
            "src/sub/mod.rs" => "macro_rules! add { ($file:literal) => { include!($file); } }",
            "src/near.rs" => " fn near() {}",
            "src/sub/near.rs" | "src/module.rs" | "src/group/inner.rs" => "fn other() {}",
            "$OUT_DIR/made.rs" => " fn made() {}",
            "src/value.rs" => " 1",
            "src/deep/all.rs" => "mod module; mod group { mod inner; }",
            "src/deep/module.rs" | "src/deep/group/inner.rs" => "fn below() {}",
            _ => return None,
        };
        Some(text.as_bytes())
    };
    let view = Expanded::read("test", "src/lib.rs", input(Edition::E2024), &(), load, || false);
    let view = view.expect("bounded crate");
    assert_eq!(view.gaps(), &[]);
    let facts = view.facts();
    assert_eq!(facts.partial(), None);
    let modules: Vec<_> = facts.files().skip(1).map(|(path, _)| path).collect();
    assert_eq!(
        modules,
        ["src/sub/mod.rs", "src/deep/module.rs", "src/deep/group/inner.rs"]
    );
    let root = facts.files().next().expect("root").1;
    let tokens = view.tokens("src/lib.rs").expect("the tokens of the root");
    for (text, path) in [
        ("fn near() {}", "src/near.rs"),
        ("fn made() {}", "$OUT_DIR/made.rs"),
        ("1", "src/value.rs"),
    ] {
        let at = root
            .source()
            .windows(text.len())
            .position(|part| part == text.as_bytes());
        let (_, _, place) = tokens.at(at.expect(text), 0).expect(text);
        assert_eq!(
            (Some(place.file), place.range.start, place.context),
            (view.file(path), 1, 0),
            "{text}"
        );
    }
}

/// Forwarded fragments hide their spelling. A transparent name, lifetime or joint operator still matches literally.
#[test]
fn transparent_tokens() {
    let src = r#"
        macro_rules! inner {
            (field 'a => u32, X) => { fn wrong() {} };
            (field 'a => $t:ty, $p:pat) => { fn good(_: $t) {} };
        }
        macro_rules! outer {
            ($id:ident $l:lifetime $op:tt $ty:ty, $p:pat) => { inner!($id $l $op $ty, $p); }
        }
        outer!(field 'a => u32, X);
        macro_rules! operator { (=>)=>{}; (= >)=>{} }
        operator!(= >);
        operator!(=>);
    "#;
    let view = expand(src, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    let calls = view.calls().iter().map(|c| (c.name.as_str(), c.arm));
    assert_eq!(
        calls.collect::<std::collections::BTreeSet<_>>(),
        [
            ("outer", Some(0)),
            ("inner", Some(1)),
            ("operator", Some(1)),
            ("operator", Some(0))
        ]
        .into()
    );
}

/// A committed expression cannot fall through to a catch-all. An attribute may replace the entire item.
#[test]
fn unavailable_input() {
    let src = "macro_rules! m { ($e:expr)=>{}; ($($t:tt)*)=>{} } m!(1+); #[foreign] fn f(){ m!(1); }";
    let view = expand(src, Edition::E2024);
    assert!(view.calls().is_empty());
    assert_eq!(view.gaps()[0].reason, Error::Unsupported("foreign".into()));
    let Error::Fragment(rsc_syntax::stream::Fragment::Expr, span, _) = &view.gaps()[1].reason else {
        panic!("expected expression error")
    };
    let end = src.find("1+").expect("input") + 2;
    assert_eq!(span.range, end..end);
}

/// A registry attribute, a reserved `rustc` name, a registered tool and a standard `derive_const` add no item.
/// `macro_escape` equals `macro_use`. A helper list keeps a built-in derive. A gap there hides the item and its calls.
/// A path of the library names the same attribute macro. The struct macros of `libc` write their derives in this form.
/// A lint tool, a module and `rustdoc` register no attribute tool.
#[test]
fn inert_attributes() {
    let src = r#"
        #![register_tool(mine)]
        #![cfg_attr(all(), register_attribute_tool(other(reflect)))]
        #![register_lint_tool(checks)]
        #[macro_escape] mod m { macro_rules! inner { () => {} } }
        #[lang = "kept"] #[rustc_reserved] #[mine::a] #[other::a::b] #[miri::a] fn kept() { inner!(); }
        #[derive_const(Clone, PartialEq)] struct S;
        #[rustc_builtin_macro(Default, attributes(default))] macro_rules! Default { () => {} }
        mod sub { #![register_tool(late)] }
        #[checks::lint_tool] fn a() {}
        #[rustdoc::no_tool] fn b() {}
        #[late::module_tool] fn c() {}
        #[mine::a] #[foreign] #[other::a] fn d() {}
        #[::core::prelude::v1::derive(::core::clone::Clone)] struct T;
        #[alloc_error_handler] fn e() {}
        #[define_opaque(T)] fn f() {}
        #[rustdoc_skip_body] fn g() {}
        #[std::prelude::v1::test] fn h() { missing!(); }
        #[core::foreign_library] fn i() {}
    "#;
    let view = expand(src, Edition::E2024);
    assert_eq!(
        view.calls().iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
        ["inner"]
    );
    assert_eq!(
        view.gaps().iter().map(|g| g.reason.clone()).collect::<Vec<_>>(),
        ["lint_tool", "no_tool", "module_tool", "foreign", "foreign_library"]
            .map(|name| Error::Unsupported(name.into()))
    );
}

/// An outer repetition still runs for empty inner rows. Counting only captured names loses the last two rows.
#[test]
fn empty_rows() {
    let source = r#"macro_rules! fill { ( $( [ $( $i:ident ),* ] )* )=>{ [ $( [ "z", $( stringify!($i) ),* ].len() ),* ] }; }
        fn f(){let _ = fill!([X,Y][][]);}"#;
    let view = expand(source, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    let facts = view.facts();
    let file = facts.files().next().expect("root").1;
    let f = file.root().child_nodes().last().expect("function");
    assert_eq!(
        f.literals()
            .map(|l| std::str::from_utf8(l.text()).expect("text"))
            .collect::<Vec<_>>(),
        [r#""z""#, r#""X""#, r#""Y""#, r#""z""#, r#""z""#]
    );
    let input = source.find("\"z\"").expect("template");
    assert_eq!(
        view.uses("lib.rs", 0, input)
            .map(|c| c.step.repetition.clone())
            .collect::<Vec<_>>(),
        [vec![0], vec![1], vec![2]]
    );
}

/// A module move preserves its logical owner. A same-named macro in that module cannot replace a $crate helper.
#[test]
fn moved_module() {
    let mut first = None;
    for path in ["old.rs", "new.rs"] {
        let root = format!(
            r#"#[macro_export] macro_rules! make {{()=>{{fn found(){{}}}}}}
            macro_rules! wrapper {{()=>{{$crate::make!();}}}}
            #[path="{path}"] mod storage;"#
        );
        let view = Traced::read(
            "test",
            "lib.rs",
            input(Edition::E2024),
            |p| match p {
                "lib.rs" => Some(root.as_bytes()),
                p if p == path => Some(b"macro_rules! make {()=>{fn wrong(){}}} wrapper!();"),
                _ => None,
            },
            || false,
        )
        .expect("module");
        assert_eq!(view.gaps(), &[]);
        let facts = view.facts();
        let (source, tree) = facts.files().nth(1).expect("module");
        assert_eq!(source, path);
        let item = tree.root().child_nodes().last().expect("generated item");
        assert!(item.tokens().any(|(_, r)| &item.source()[r] == b"found"));
        let entry = (
            view.calls()[0].anchor.clone().expect("wrapper"),
            view.calls()[1].anchor.clone().expect("helper"),
            facts.definition_anchor(1, item.range().start).expect("function"),
        );
        if let Some(previous) = first {
            assert_eq!(entry, previous);
        }
        first = Some(entry);
    }
}

/// A long repetition must charge each parsed fragment. Rebuilding every suffix exhausted the unit budget.
#[test]
fn repeated_fragments() {
    let mut src = String::from("macro_rules! list { ($($x:literal,)*)=>{const ITEMS:&[usize]=&[$($x,)*];} } list!{");
    src.push_str(&"0,".repeat(4200));
    src.push_str("7,}");
    let view = expand(&src, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    let last = src.rfind('7').expect("last literal");
    let leaf = view.uses("lib.rs", 0, last).next().expect("final capture");
    assert_eq!(leaf.step.repetition, [4200]);
    assert_eq!(leaf.span.range, last..last + 1);
}

/// Independent modules must not exhaust the round budget. A macro-use module still affects later calls outside it.
#[test]
fn sibling_scopes() {
    use std::fmt::Write as _;
    let mut src = String::from("macro_rules! install {()=>{macro_rules! m {()=>{fn generated(){}}}}}");
    for i in 0..260 {
        write!(src, "mod a{i} {{ install!(); m!(); }}").expect("module");
    }
    src.push_str("#[macro_use] mod shared { install!(); } m!(); fn caller(){generated()}");
    let view = expand(&src, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    let facts = view.facts();
    let caller = facts
        .files()
        .next()
        .expect("root")
        .1
        .root()
        .child_nodes()
        .last()
        .expect("caller");
    assert!(matches!(
        facts.named(0, caller.range().start, &["generated"], true),
        Some(Named::Local(0, _))
    ));
}

/// A forwarded attribute item stays opaque. Matching its spelling instead would select the first arm.
#[test]
fn meta_forwarding() {
    let src = r#"
        macro_rules! nested {
            (cfg(target_arch = "aarch64")) => { compile_error!("transparent meta"); };
            ($m:meta) => { #[$m] pub const CHOSEN:u8=17; };
        }
        macro_rules! forward { ($m:meta) => { nested!($m); }; }
        forward!(cfg(target_arch = "aarch64"));
        macro_rules! value { ($m:meta) => { #[$m] pub const DOC:u8=13; }; }
        value!(doc = "retained");
        fn read()->u8 { CHOSEN + DOC }
    "#;
    let mut input = input(Edition::E2024);
    input.cfg = &|k, v| Some(k == "target_arch" && v == Some("aarch64"));
    let view = Traced::read("unit", "lib.rs", input, |_| Some(src.as_bytes()), || false).expect("forward");
    assert_eq!(view.gaps(), &[]);
    assert_eq!(
        view.calls().iter().find(|c| c.name == "nested").expect("nested").arm,
        Some(1)
    );
    let facts = view.facts();
    let caller = facts
        .files()
        .next()
        .expect("root")
        .1
        .root()
        .child_nodes()
        .last()
        .expect("caller");
    for name in ["CHOSEN", "DOC"] {
        assert!(matches!(
            facts.named(0, caller.range().start, &[name], true),
            Some(Named::Local(0, _))
        ));
    }
}

/// Match outer and inner documentation as attributes. A raw delimiter that is too short loses the final hash.
#[test]
fn documentation_tokens() {
    let src = r###"
        macro_rules! read {
            (# [doc = $x:literal])=>{($x, stringify!($x))};
            (# ! [doc = $x:literal])=>{($x, stringify!($x))};
        }
        pub const A:(&str,&str)=read!(
            /// Hello "a"#
        );
        pub const B:(&str,&str)=read!(/*! inner */);
        pub const C:(&str,&str)=read!(/** outer */);
    "###;
    let view = expand(src, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    let facts = view.facts();
    let tree = facts.files().next().expect("root").1;
    for (prefix, want, arm) in [
        ("///", "r##\" Hello \"a\"#\"##", 0),
        ("/*!", "r\" inner \"", 1),
        ("/**", "r\" outer \"", 0),
    ] {
        let at = src.find(prefix).expect("comment");
        let mut uses = view.uses("lib.rs", 0, at);
        let copy = uses.next().expect("attribute literal");
        assert_eq!(&tree.source()[copy.range], want.as_bytes());
        assert_eq!(view.calls()[copy.step.call].arm, Some(arm));
        let combined = uses.next().expect("stringified spelling");
        assert_eq!(&tree.source()[combined.range], format!("{want:?}").as_bytes());
    }
}

/// A large unused arm must not consume the matching budget again for every use of a small arm.
#[test]
fn shared_definition() {
    use std::fmt::Write as _;
    let mut src = String::from("macro_rules! pick { (large) => { [");
    src.push_str(&"0,".repeat(8192));
    src.push_str("] }; ($x:literal) => { $x } } const VALUES: &[usize] = &[");
    for n in 0..1024 {
        write!(src, "pick!({n}),").expect("element");
    }
    src.push_str("];");
    let view = expand(&src, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    let last = src.rfind("1023").expect("last literal");
    let leaf = view.uses("lib.rs", 0, last).next().expect("last capture");
    assert_eq!(leaf.span.range, last..last + 4);
    assert_eq!(view.calls()[leaf.step.call].arm, Some(1));
}

/// Contract: the round that expands a call also reads its output, as rustc does.
/// Catches one round for each level of a recursive macro. The pinned `object` has 600 levels in one crate.
#[test]
fn deep_calls() {
    // The number of the source tokens limits the tokens of all levels.
    let src = format!(
        "#![recursion_limit = \"512\"] const ROOM: &[u8] = &[{}];
        macro_rules! walk {{ () => {{}}; ($i:ident $($t:tt)*) => {{ walk!($($t)*); }} }} walk!({});",
        "0, ".repeat(500),
        "x ".repeat(300)
    );
    let view = expand(&src, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    assert_eq!(view.calls().len(), 301);
}

/// A failed substitution remains a gap. Repeating its partial output during unrelated work exhausted the token budget.
#[test]
fn rejected_output() {
    let mut src = String::from("macro_rules! reject { ($($x:ident),*) => {");
    src.push_str(&"const _: u8 = 0;".repeat(512));
    src.push_str(" $(fn $x(){})+ } } reject!(); mod other;");
    let other = format!(
        "macro_rules! step {{ () => {{fn done(){{}}}}; (x $($t:tt)*) => {{step!($($t)*);}} }} step!({});",
        "x ".repeat(115)
    );
    let view = Traced::read(
        "test",
        "lib.rs",
        input(Edition::E2024),
        |p| match p {
            "lib.rs" => Some(src.as_bytes()),
            "other.rs" => Some(other.as_bytes()),
            _ => None,
        },
        || false,
    )
    .expect("bounded crate");
    let [gap] = view.gaps() else {
        panic!("one failed repetition")
    };
    assert_eq!(gap.reason, Error::Repetition);
    assert_eq!(gap.name, "reject");
    assert_eq!(view.calls().last().expect("base case").arm, Some(0));
}

/// A call in a captured item can define a macro for the next item. The pin gives E0659 against the earlier `m`.
/// Without a stop, the next item uses the earlier definition.
#[test]
fn captured_definition() {
    let src = "
        macro_rules! m { () => { 0 } }
        macro_rules! wrap { ($i:item) => { $i } }
        macro_rules! install { () => { macro_rules! m { () => { 1 } } } }
        wrap! { install! {} }
        pub const V: u8 = m!();
    ";
    let view = expand(src, Edition::E2021);
    let gaps = view.gaps().iter().map(|g| (&*g.name, &g.reason)).collect::<Vec<_>>();
    assert_eq!(gaps, [("m", &Error::Ambiguous)]);
}

/// Each call of `both` defines its own helpers, and one helper calls the other. The pin compiles this code. Without the
/// ancestors of the call, the second `one` is ambiguous, so the crate misses its items.
#[test]
fn repeated_helpers() {
    let src = "
        macro_rules! both { ($a:ident, $b:ident) => {
            macro_rules! one { ($n:ident) => { pub const $n: u8 = 1; } }
            macro_rules! two { ($n:ident) => { one!($n); } }
            two!($a);
            two!($b);
        } }
        both!(A, B);
        both!(C, D);
    ";
    let view = expand(src, Edition::E2021);
    assert_eq!(view.gaps(), &[]);
    let facts = view.facts();
    let root = facts.files().next().expect("root").1.root();
    let last = root.child_nodes().last().expect("the last constant");
    for name in ["A", "B", "C", "D"] {
        let found = facts.named(0, last.range().start, &[name], true);
        assert!(matches!(found, Some(Named::Local(0, _))), "{name}");
    }
}

/// An attribute joins the call of a captured item, and the output replaces the whole group.
/// Without its closing delimiter, the group stops the request, as in the `cfg_if!` items of the pinned `libc`.
#[test]
fn captured_call() {
    let src = "
        macro_rules! gate { ($($i:item)*) => { $( #[allow(unused)] $i )* } }
        macro_rules! make { ($n:ident) => { pub fn $n() {} } }
        gate! { gate! { make!(first); } make! { second } pub fn third() {} }
    ";
    let view = expand(src, Edition::E2021);
    assert_eq!(view.gaps(), &[]);
    let facts = view.facts();
    let root = facts.files().next().expect("root").1.root();
    let text = str::from_utf8(root.text()).expect("text");
    let names = text.split("pub fn ").skip(2).map(|item| item.split([' ', '(']).next());
    assert_eq!(
        names.collect::<Vec<_>>(),
        [Some("first"), Some("second"), Some("third")],
        "{text}"
    );
}

/// A brace call in a block is a statement call, also after an attribute and at the end of the block. The output replaces
/// the attribute. It ends its last expression when another statement follows. The pin prints these statements.
/// As an expression, the output cannot hold `let`. Without the end, `drop(x)` and `-1` become one subtraction.
#[test]
fn statement_calls() {
    let macros = "
        macro_rules! all { ($($t:tt)*) => { $($t)* } }
        macro_rules! each { ($($e:expr),*) => { $($e);* } }
        macro_rules! only { ($c:meta; $e:expr) => { #[$c] $e } }
    ";
    for (body, want) in [
        ("all! { let y = x; y }", "let y = x ; y"),
        ("#[allow(unused)] all! { let y = x; y }", "let y = x ; y"),
        ("all![let y = x;]; y", "let y = x ; ; y"),
        ("each! { x + 1, x + 2 } x", "( x + 1 ) ; ( x + 2 ) ; x"),
        ("each! { drop(x) } -1", "( drop ( x ) ) ; - 1"),
        (
            "only! { allow(unused); if x { return } } x",
            "# [ allow ( unused ) ] ( if x { return } ) ; x",
        ),
        ("#[allow(unused)] all! {} x", "x"),
    ] {
        let src = format!("{macros} fn f(x: T) -> T {{ {body} }}");
        let view = expand(&src, Edition::E2024);
        assert_eq!(view.gaps(), &[], "{body}");
        let facts = view.facts();
        let root = facts.files().next().expect("root").1.root();
        let words = root.tokens().filter(|(kind, _)| *kind != rsc_syntax::Kind::Whitespace);
        let text = words
            .map(|(_, range)| str::from_utf8(&root.source()[range]).expect("text"))
            .collect::<Vec<_>>();
        assert!(text.join(" ").ends_with(&format!("{{ {want} }}")), "{body}\n{text:?}");
    }
}

/// An attribute before an arm, an argument, a field or an element decides that part only. The pin keeps these literals.
/// The tree has no node for such a part. An attribute that decides the whole `match` hides each other arm without a gap.
#[test]
fn attributed_parts() {
    let src = "
        macro_rules! m { ($n:literal) => { $n } }
        fn f(x: u8, s: S) -> [u8; 2] {
            match x {
                #[cfg(off)] 0 => m!(10),
                1 => m!(11),
                #[cfg(off)] 2 => { m!(12) }
                3 if m!(13) == x => { m!(14) }
                #[cfg(not(off))] _ => m!(15),
            };
            g(#[cfg(off)] m!(16), m!(17));
            S { #[cfg(off)] a: m!(18), b: m!(19) };
            let S { #[cfg(off)] c: m!(24), a: m!(25), .. } = s else { return };
            [m!(22), #[cfg(off)] m!(23)]
        }
    ";
    let view = expand(src, Edition::E2021);
    assert_eq!(view.gaps(), &[]);
    let kept = ["11", "13", "14", "15", "17", "19", "22", "25"];
    let mut inputs: Vec<_> = view
        .calls()
        .iter()
        .map(|c| src.get(c.inputs[0].range.clone()))
        .collect();
    inputs.sort_unstable();
    assert_eq!(inputs, kept.map(Some));
    let facts = Crate::read("lib.rs", &input(Edition::E2021), &mut |_| Some(src.as_bytes()));
    for number in 10..26 {
        let text = number.to_string();
        let Some(at) = src.find(&format!("({text})")) else {
            continue;
        };
        let active = facts.active(0, &(at..at + 4));
        assert_eq!(active, Some(kept.contains(&text.as_str())), "{text}");
    }
}

/// A rule reads the arguments of a standard macro as nodes. A macro of the crate with that name can read other input,
/// also when another file defines it, so its groups stay opaque.
#[test]
fn arguments_of_standard_macros() {
    let load = |path: &str| -> Option<&[u8]> {
        Some(match path {
            "lib.rs" => b"mod m; fn f() { dbg!(a, b); vec![c]; matches!(d, 1); }",
            "m.rs" => b"macro_rules! vec { () => {} } pub(crate) macro dbg() {} fn g() { matches!(a, b) }",
            _ => return None,
        })
    };
    let facts = Crate::read("lib.rs", &input(Edition::E2024), &mut |path| load(path));
    let groups = facts.files().flat_map(|(_, tree)| {
        let calls = tree.root().descendants().filter(|n| n.kind() == N::Expression);
        calls.filter_map(|n| n.child_nodes().find(|c| c.kind() == N::TokenTree))
    });
    let arguments: Vec<_> = groups.map(|g| g.child_nodes().count()).collect();
    assert_eq!(arguments, [0, 0, 2, 2]);
}

/// A rule needs the outside item behind a name. A glob import of a module of the crate passes on the imports of that
/// module. A glob import of another crate has unknown names, so the facts give its path.
/// Oracle: the Rust reference (Use declarations).
#[test]
fn outside_items_behind_globs() {
    let src = "use std::sync::Arc; mod tests { use super::*; use std::collections::*; fn f() {} } fn g() {}";
    let facts = Crate::read("lib.rs", &input(Edition::E2024), &mut |_| Some(src.as_bytes()));
    let [inner, outer] = ["fn f", "fn g"].map(|text| src.find(text).expect("function"));
    let arc = Some(Named::Foreign("std::sync::Arc".to_owned()));
    assert_eq!(facts.named(0, inner, &["Arc"], false), arc);
    assert_eq!(facts.named(0, inner, &["HashMap"], false), Some(Named::Glob(true)));
    assert_eq!(facts.globs(0, inner).collect::<Vec<_>>(), ["std::collections"]);
    assert_eq!(facts.globs(0, outer).count(), 0);
}

/// Contract: when two glob imports give one item, each place that one of them reaches has the name. Catches a public
/// trait of the pinned `arrow-array` that had no name outside its module, because a private import came first.
/// Oracle: the pinned compiler accepts `Item` in `f`.
#[test]
fn glob_imports_of_one_item() {
    let src = "mod a { use crate::b::*; pub use c::*; mod c { pub use crate::b::Item; } } use a::*; \
               mod b { pub struct Item; } fn f() {}";
    let facts = Crate::read("lib.rs", &input(Edition::E2024), &mut |_| Some(src.as_bytes()));
    let [item, f] = ["pub struct Item", "fn f"].map(|text| src.find(text).expect("item"));
    assert_eq!(facts.named(0, f, &["Item"], false), Some(Named::Local(0, item)));
}

/// Contract: a local name of an outside item gives its path from the name of its crate.
/// Catches a crate that `extern crate` renames, a renamed module behind `self` or `crate`, an item with the name of its
/// crate and a name of the prelude. Each of them hid an item of a pinned package.
/// Oracle: the Rust reference (Extern crate declarations; Use declarations; Preludes).
#[test]
fn renamed_outside_items() {
    let source = "
        extern crate alloc as heap;
        extern crate self as own;
        use core::mem as memory;
        mod item { pub struct Local; }
        mod inner {
            use Option::{self as Maybe, Some as Just};
            use heap::vec as list;
            use heap::{alloc, vec::Vec as List, string::*};
            use self::list::IntoIter;
            use crate::memory::MaybeUninit;
            fn probe() {}
        }
    ";
    let facts = Crate::read("lib.rs", &input(Edition::E2024), &mut |_| Some(source.as_bytes()));
    let probe = source.find("fn probe").expect("probe");
    let named = |path: &[&str]| facts.named(0, probe, path, false);
    let outside = |path: &str| Some(Named::Foreign(path.to_owned()));
    for (path, expected) in [
        (&["heap", "rc", "Rc"][..], "alloc::rc::Rc"),
        (&["alloc"], "alloc::alloc"),
        (&["alloc", "Layout"], "alloc::alloc::Layout"),
        (&["List"], "alloc::vec::Vec"),
        (&["IntoIter"], "alloc::vec::IntoIter"),
        (&["MaybeUninit"], "core::mem::MaybeUninit"),
        (&["Maybe"], "std::prelude::v1::Option"),
        (&["Just"], "std::prelude::v1::Option::Some"),
    ] {
        assert_eq!(named(path), outside(expected), "{path:?}");
    }
    let local = source.find("pub struct Local").expect("local type");
    assert_eq!(named(&["own", "item", "Local"]), Some(Named::Local(0, local)));
    assert_eq!(facts.globs(0, probe).collect::<Vec<_>>(), ["alloc::string"]);
}

/// Contract: `self` starts at the module of an import in each edition. Catches a module of Rust 2015 that renames a crate,
/// as in the pinned `brotli`: each item behind that name was unknown.
/// Oracle: the Rust reference (Use declarations; Paths).
#[test]
fn renamed_crate_in_a_module_of_rust_2015() {
    let src = "mod m { extern crate dependency as heap; use self::heap::Item; fn f() {} }";
    let facts = Crate::read("lib.rs", &input(Edition::E2015), &mut |_| Some(src.as_bytes()));
    let f = src.find("fn f").expect("function");
    let item = Some(Named::Foreign("dependency::Item".to_owned()));
    assert_eq!(facts.named(0, f, &["Item"], false), item);
}

/// Contract: an inner `#![macro_use]` has the effect of the attribute on the `mod` item.
/// Catches a crate that keeps each macro of such a file to itself, as the pinned `object` would.
/// Oracle: the Rust reference (The macro_use attribute).
#[test]
fn inner_macro_use() {
    let files = [
        ("lib.rs", "mod macros; const V: u8 = seven!();"),
        ("macros.rs", "#![macro_use] macro_rules! seven { () => { 7 } }"),
    ];
    let load = |path: &str| files.iter().find(|f| f.0 == path).map(|f| f.1.as_bytes());
    let view = Traced::read("test", "lib.rs", input(Edition::E2024), load, || false).expect("bounded crate");
    assert_eq!(view.gaps(), &[]);
    assert_eq!(view.calls().len(), 1);
}

/// Contract: a `$` before the end of a group is a token, a captured path names the macro of a call, and a captured statement
/// needs no `;`. Catches a gap for `Token![$]` of the pinned `syn` and for a macro that calls another one by its path.
/// Oracle: the pin compiles this crate.
#[test]
fn forwarded_forms() {
    let source = "macro_rules! token { [$] => { fn one() {} }; [;] => { fn two() {} } }
        macro_rules! call { ($m:path, $($t:tt)*) => { $m! { $($t)* } } }
        macro_rules! run { ($m:path, $s:stmt) => { fn three() { $m!($); loop { $s } } } }
        call!(token, $);
        call!(self::token, ;);
        run!(token, break);
        use token;";
    let view = expand(source, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    let arms = view.calls().iter().filter(|c| c.name.ends_with("token"));
    assert_eq!(arms.map(|c| c.arm).collect::<Vec<_>>(), [Some(0), Some(1), Some(0)]);
}

/// Contract: a macro or a call that a person has not finished is a gap of that call.
/// Catches a refusal of the whole crate. It takes each type and each name from the editor during such an edit.
#[test]
fn unfinished_macros() {
    let source = "macro_rules! one { () => { 1 } } macro_rules! half const A: u8 = half!(); const B: u8 = one!(); fn f() { one!(";
    let view = expand(source, Edition::E2024);
    assert_eq!(view.calls().iter().map(|c| &*c.name).collect::<Vec<_>>(), ["one"]);
    let gaps = view.gaps().iter().filter(|g| g.site.is_some());
    assert_eq!(
        gaps.map(|g| (&*g.name, &g.reason)).collect::<Vec<_>>(),
        [("half", &Error::Definition), ("one", &Error::Definition)]
    );
}

/// The compiler removes a `#[test]` function without `cfg(test)`. The host states this configuration.
#[test]
fn test_functions() {
    for state in [Some(true), Some(false), None] {
        let cfg = |key: &str, _: Option<&str>| if key == "test" { state } else { Some(false) };
        let input = Input {
            edition: Edition::E2024,
            crates: &[],
            cfg: &cfg,
        };
        let facts = Crate::read("lib.rs", &input, &mut |_| Some(b"#[test] fn t() { f() }"));
        assert_eq!(facts.active(0, &(17..20)), state);
    }
}

/// The root attributes that hold for the host state the library and the features. An attribute that the host cannot
/// decide can state another library, so the library is unknown.
#[test]
fn root_attributes() {
    let cfg = |key: &str, _: Option<&str>| (key != "unknown").then_some(key == "on");
    let read = |src: &'static str| {
        let input = Input {
            edition: Edition::E2024,
            crates: &[],
            cfg: &cfg,
        };
        Crate::read("lib.rs", &input, &mut |_| Some(src.as_bytes()))
    };
    for (src, library, feature) in [
        ("fn f() {}", Some("std"), false),
        ("#![no_std] #![feature(never_type)]", Some("core"), true),
        (
            "#![cfg_attr(on, no_std)] #![cfg_attr(on, feature(never_type))]",
            Some("core"),
            true,
        ),
        (
            "#![cfg_attr(off, no_std)] #![cfg_attr(off, feature(never_type))]",
            Some("std"),
            false,
        ),
        ("#![cfg_attr(unknown, no_std)]", None, false),
        ("#![feature(no_core)] #![no_core]", None, false),
    ] {
        let facts = read(src);
        assert_eq!(
            (facts.library(), facts.feature("never_type")),
            (library, feature),
            "{src}"
        );
    }
    // An attribute under a condition has the state of the condition. Its item stays active.
    let src = "#[cfg_attr(on, inline)] fn a() {} #[cfg_attr(off, cold)] fn b() {} #[cfg_attr(unknown, track_caller)] fn c() {}";
    let facts = read(src);
    for (text, active) in [
        ("inline", Some(true)),
        ("cold", Some(false)),
        ("track_caller", None),
        ("fn b", Some(true)),
    ] {
        let at = src.find(text).expect("text");
        assert_eq!(facts.active(0, &(at..at + text.len())), active, "{text}");
    }
}

/// The pin expands a call in each type and constant of an item: a field, a variant, a header, a signature and a default.
/// A walk of function bodies alone loses the other calls without a gap, as `pattern_type!` in the pinned `core`.
#[test]
fn item_calls() {
    let src = "
        macro_rules! t { ($t:ty) => { $t } }
        macro_rules! n { ($n:literal) => { $n } }
        pub struct A { pub x: t!(u8), pub y: Vec<t!(u16)> }
        pub struct B(t!(u32), [u8; n!(2)]);
        pub union C { a: t!(u64) }
        pub enum D { X(t!(i8)), Y { z: t!(i16) }, #[cfg(off)] W(t!(off)) }
        #[repr(u8)] pub enum E { P = n!(3), #[cfg(off)] Q = n!(4) }
        pub trait F: Into<t!(i32)> { type T: Into<t!(i64)>; fn f(x: t!(i128)) -> t!(u128); const N: t!(usize); }
        impl From<t!(A)> for t!(B) where t!(u8): Copy { fn from(a: t!(A)) -> Self { B(1, [0; 2]) } }
        impl t!(A) { pub const M: t!(isize) = n!(5); }
        extern \"C\" { pub fn g(x: t!(f32)) -> t!(f64); pub static H: t!(char); #[cfg(off)] fn i(x: t!(off)); }
        pub struct G<T: Into<t!(bool)> = t!(bool)>(T);
        pub fn h<T>(x: T) where T: Into<t!(str)> {}
    ";
    let view = expand(src, Edition::E2021);
    assert_eq!(view.gaps(), &[]);
    let mut inputs: Vec<_> = view
        .calls()
        .iter()
        .map(|c| src.get(c.inputs[0].range.clone()).expect("input"))
        .collect();
    inputs.sort_unstable();
    let kept = "2 3 5 A A A B bool bool char f32 f64 i128 i16 i32 i64 i8 isize str u128 u16 u32 u64 u8 u8 usize";
    assert_eq!(inputs.join(" "), kept);
}

/// An attribute item ends before an arrow or a comparison. Its `=` as the start of a value rejects a list of
/// configuration arms, as in the pinned `compiler_builtins`.
#[test]
fn attribute_arrow() {
    let src = r#"
        macro_rules! pick { ($c:meta => $v:literal) => { #[$c] pub const A: u8 = $v; } }
        macro_rules! same { ($c:meta == $v:literal) => { #[$c] pub const B: u8 = $v; } }
        pick!(inline => 1);
        pick!(doc = "text" => 2);
        pick!(cfg(all()) => 3);
        same!(inline == 4);
    "#;
    let view = expand(src, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    assert_eq!(view.calls().len(), 4);
}

/// A nullable repetition exposes its suffix. Checking only `$` rejects valid calls and can hide an invalid suffix.
#[test]
fn fragment_followers() {
    let source = r#"
        macro_rules! check {
            (($($name:ident: $ty:ty = $arg:expr),* $(,)?) => $v:expr $(,)?) => {
                $(const $name:$ty = $arg;)*
                const RESULT: bool = $v;
            }
        }
        check!((N: usize = 2,) => N == 2,);
        macro_rules! list { ($v:expr $(,)+ end) => { const LAST: usize = $v; } }
        list!(7,,end);
        fn read() { let _ = (N, RESULT, LAST); }
    "#;
    let view = expand(source, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    let facts = view.facts();
    let caller = facts
        .files()
        .next()
        .expect("root")
        .1
        .root()
        .child_nodes()
        .last()
        .expect("reader");
    for name in ["N", "RESULT", "LAST"] {
        assert!(
            matches!(
                facts.named(0, caller.range().start, &[name], true),
                Some(Named::Local(0, _))
            ),
            "{name}"
        );
    }
    for pattern in [
        "$e:expr $(,)? bad",
        "$($e:expr),* bad",
        "$e:expr $(=> $t:ty)? +",
        "$($v:vis)?",
    ] {
        let src = format!("macro_rules! m {{ ({pattern}) => {{}} }} m!();");
        let view = expand(&src, Edition::E2024);
        assert_eq!(
            view.gaps().first().map(|g| &g.reason),
            Some(&Error::Definition),
            "{pattern}"
        );
    }
}

/// A generated matcher owns its unbound names. Dropping its dollar sign loses the inner capture and its source map.
#[test]
fn generated_matcher() {
    let source = r#"
        macro_rules! generate {
            ($offset:literal, $($name:ident),+) => {$(
                fn $name() -> u32 {
                    macro_rules! add { ($value:expr) => { $value + $offset } }
                    let value = 37;
                    add!(value)
                }
            )+}
        }
        generate!(5, first, second);
        fn use_both() -> u32 { first() + second() }
    "#;
    let view = expand(source, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    let [outer, first, second] = view.calls() else {
        panic!("two generated calls")
    };
    assert_eq!(outer.name, "generate");
    let at = source.find("value)").expect("inner argument");
    for call in [first, second] {
        assert_eq!(call.name, "add");
        assert_eq!(call.parent, Some(0));
        let [capture] = call.captures.as_slice() else {
            panic!("one argument")
        };
        assert_eq!(capture.name, "value");
        assert_eq!(capture.inputs[0].range, at..at + 5);
    }
    let offset = source.find("5, first").expect("outer argument");
    let copies: Vec<_> = view
        .uses("lib.rs", 0, offset)
        .filter(|leaf| leaf.step.call != 0)
        .map(|leaf| leaf.step.call)
        .collect();
    assert_eq!(copies, [1, 2]);
}

/// Repeated attributes, generated items and `cfg!` share the unit's fixed options. A later read can change each answer.
#[test]
fn configured_rounds() {
    let source = br#"macro_rules! emit { () => { #[cfg(mode)] fn generated() {} } }
        #[cfg(mode)] emit!(); const ON: bool = cfg!(mode); const FAST: bool = cfg!(mode="fast");"#;
    for enabled in [true, false] {
        let seen = std::cell::RefCell::new(Vec::new());
        let cfg = |name: &str, value: Option<&str>| {
            seen.borrow_mut().push((name.to_owned(), value.map(str::to_owned)));
            Some(if value.is_some() { !enabled } else { enabled })
        };
        let view = Traced::read(
            "cfg",
            "lib.rs",
            Input {
                cfg: &cfg,
                ..input(Edition::E2024)
            },
            |_| Some(source),
            || false,
        )
        .expect("configured");
        assert_eq!(view.gaps(), &[]);
        assert_eq!(
            *seen.borrow(),
            [("mode".into(), None), ("mode".into(), Some("fast".into()))]
        );
        let facts = view.facts();
        let tree = facts.files().next().expect("root").1;
        let item = tree.root().child_nodes().last().expect("last constant");
        let binding = facts.named(0, item.range().start, &["generated"], true);
        if enabled {
            assert!(matches!(binding, Some(Named::Local(0, _))));
        } else {
            assert_eq!(binding, Some(Named::Free));
        }
        let values: Vec<_> = tree
            .root()
            .descendants()
            .filter(|n| n.kind() == N::Literal)
            .map(|n| n.text())
            .collect();
        let expected: &[&[u8]] = if enabled {
            &[b"true", b"false"]
        } else {
            &[b"false", b"true"]
        };
        assert_eq!(values, expected);
    }
}

/// A forwarded literal or path must include its closing marker. A stray marker selects the fallback arm.
#[test]
fn forwarded_fragment_ends() {
    let source = r#"
        mod data { pub const N: usize = 7; }
        macro_rules! make {
            ($ok:expr, $size:expr, $path:path) => {
                const GOOD: bool = $ok;
                const TABLE: [usize; $size] = [$path; $size];
            };
            ($($other:tt)*) => { const WRONG: bool = false; };
        }
        macro_rules! pass {
            ($lo:literal, $hi:literal, $len:literal, $p:path) => {
                make!($lo <= 5 && 5 <= $hi, $len, $p);
            }
        }
        pass!(1, 8, 4, data::N);
        fn read() -> (bool, usize) { (GOOD, TABLE[3]) }
    "#;
    let view = expand(source, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    let [_, inner] = view.calls() else {
        panic!("one forwarded call")
    };
    assert_eq!(
        (inner.name.as_str(), inner.parent, inner.arm),
        ("make", Some(0), Some(0))
    );
    let facts = view.facts();
    let root = facts.files().next().expect("root").1.root();
    let mut items = root.child_nodes().skip(3);
    let good = items.next().expect("condition");
    let table = items.next().expect("array");
    let read = items.next().expect("reader");
    for (name, item) in [("GOOD", good), ("TABLE", table)] {
        assert_eq!(
            facts.named(0, read.range().start, &[name], true),
            Some(Named::Local(0, item.range().start))
        );
    }
    let at = source.find("4, data").expect("size");
    let uses = view.uses("lib.rs", 0, at).collect::<Vec<_>>();
    assert_eq!(uses.len(), 2);
    for copy in uses {
        assert_eq!(copy.span.range, at..at + 1);
        assert_eq!(copy.step.call, 1);
        assert_eq!(view.origin("lib.rs", copy.range.start).as_ref(), Some(&copy));
    }
}

/// An opaque argument keeps its physical nesting budget.
/// Counting each capture as a source group loses the last arm and the next item.
#[test]
fn recursive_expression_groups() {
    let source = r#"
        macro_rules! descend {
            ($n:expr, $head:ident $($tail:ident)*) => { descend!(($n - 1), $($tail)*); };
            ($n:expr,) => { const LAST: usize = $n; };
        }
        descend!(32, T T T T T T T T T T T T T T T T T T T T T T T T T T T T T T T T);
        const AFTER: [u8; LAST] = [];
    "#;
    let view = expand(source, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    let base = view.calls().last().expect("base case");
    assert_eq!((base.arm, base.parent), (Some(1), Some(31)));
    let facts = view.facts();
    let root = facts.files().next().expect("root").1.root();
    let mut items = root.child_nodes().skip(1);
    let last = items.next().expect("base declaration");
    let after = items.next().expect("array");
    assert_eq!(
        facts.named(0, after.range().start, &["LAST"], true),
        Some(Named::Local(0, last.range().start))
    );
    let mut literals = last.literals();
    assert_eq!(literals.next().expect("initial size").text(), b"32");
    assert_eq!(literals.map(|l| l.text()).collect::<Vec<_>>(), [b"1"; 32]);
    assert_eq!(last.operators().map(|op| op.text()).collect::<Vec<_>>(), [b"-"; 32]);
}

/// An attribute can precede a type and a literal tag can select another arm.
/// Starting the type parser on either token invents an ambiguity or a type error.
#[test]
fn type_arm_dispatch() {
    let source = r#"
        macro_rules! emit {
            ($(#[$a:meta])* $t:ty) => { emit!(@item $t); };
            (@item $t:ty) => { pub type Word = $t; };
        }
        emit!(#[doc = "width"] u16);
        pub const VALUE: Word = 65535u16;
    "#;
    let view = expand(source, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    let [outer, inner] = view.calls() else {
        panic!("two arms")
    };
    assert_eq!((outer.arm, inner.arm, inner.parent), (Some(0), Some(1), Some(0)));
    let facts = view.facts();
    let root = facts.files().next().expect("root").1.root();
    let mut items = root.child_nodes().skip(1);
    let alias = items.next().expect("alias");
    let value = items.next().expect("constant");
    assert_eq!(
        facts.named(0, value.range().start, &["Word"], false),
        Some(Named::Local(0, alias.range().start))
    );
}

/// The matcher considers a whole punctuation token. Splitting a joint operator commits to an invalid type.
/// A real type start still competes with a token tree, even across edition changes. A capture that takes a token of a later
/// arm gives an error for a valid call.
/// Oracle: the pin, for each kind and first token.
#[test]
fn start_tokens() {
    for (kind, arg, arm) in [
        ("ty", "<-", 1),
        ("ty", "!=", 1),
        ("ty", "::core::primitive::u8", 0),
        ("ty", "&&u8", 0),
        ("ty", "<<=", 1),
        ("ty", "_", 0),
        ("expr", "=> 1", 1),
        ("expr", "*= 1", 1),
        ("expr", "as u8", 1),
        ("expr", "..1", 0),
        ("expr", "|| 1", 0),
        ("expr", "'a: loop {}", 0),
        ("pat", "=> x", 1),
        ("pat", "|| x", 1),
        ("pat", "| x", 0),
        ("pat", "..1", 0),
        ("pat", "..=1", 1),
        ("path", "=> x", 1),
        ("path", "<u8>::MAX", 1),
        ("path", "::core::u8", 0),
    ] {
        let src = format!("macro_rules! m {{ ($t:{kind})=>{{}}; ($($t:tt)*)=>{{}} }} m!({arg});");
        let view = expand(&src, Edition::E2024);
        assert_eq!(view.gaps(), &[], "{kind} {arg}");
        assert_eq!(view.calls()[0].arm, Some(arm), "{kind} {arg}");
    }
    let src = "macro_rules! m { ($($x:tt)* $t:ty)=>{}; ($($y:tt)*)=>{} } m!(gen);";
    let old = expand(src, Edition::E2021);
    assert_eq!(old.gaps()[0].reason, Error::Ambiguous);
    let new = expand(src, Edition::E2024);
    assert_eq!(new.gaps(), &[]);
    assert_eq!(new.calls()[0].arm, Some(1));
}

/// A forwarded condition keeps the context and the range of the caller. Only the default message
/// names its spelling. The context of the operation would bind the `ok` of the template.
/// A message marked as a combined use would refuse each edit of the condition. A nested call expands after its assertion.
#[test]
fn assertion_tokens() {
    let source = r#"
        #[rustc_builtin_macro(assert)] #[macro_export] macro_rules! verify { ($($t:tt)*) => {()} }
        macro_rules! panic { ($($t:tt)*) => { loop {} } }
        macro_rules! check { ($v:expr) => {{ let ok = false; verify!($v); ok }} }
        macro_rules! same { ($v:expr) => { $v } }
        const LIMIT: u32 = 7;
        macro_rules! limit { ($e:expr) => { $crate::verify!($e < $crate::LIMIT) } }
        const OK: () = verify!(true);
        fn f(ok: bool, n: u32) -> bool {
            limit!(n);
            verify!(same!(ok), "explicit");
            check!(ok)
        }
    "#;
    let view = expand(source, Edition::E2018);
    assert_eq!(view.gaps(), &[]);
    let facts = view.facts();
    let text = str::from_utf8(facts.files().next().expect("file").1.source()).expect("text");
    let dense = text.split_whitespace().collect::<String>();
    assert!(
        dense.contains(r#"constOK:()=(if!(true){crate::panicking::panic("assertionfailed:true")});"#),
        "{text}"
    );
    assert!(text.contains(r#""assertion failed: n < crate::LIMIT""#), "{text}");
    let names = view
        .calls()
        .iter()
        .map(|c| (c.name.as_str(), c.parent, c.arm))
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            ("verify", None, None),
            ("limit", None, Some(0)),
            ("crate::verify", Some(1), None),
            ("verify", None, None),
            ("same", Some(3), Some(0)),
            ("panic", Some(3), Some(0)),
            ("check", None, Some(0)),
            ("verify", Some(6), None),
        ]
    );
    let call = &view.calls()[3];
    let written = r#"verify!(same!(ok), "explicit")"#;
    let start = source.find(written).expect("call");
    assert_eq!(call.site.range, start..start + written.len());
    assert_eq!(call.inputs.len(), 7);
    let uses = |at: usize| {
        view.uses("lib.rs", 0, at)
            .map(|u| (text.get(u.range.clone()).expect("token"), u.step.contribution.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        uses(source.find("n);").expect("limit operand")),
        [("n", Contribution::Capture("cond".into()))]
    );
    let message = view
        .occurrences("lib.rs")
        .find(|o| text.get(o.range.clone()) == Some(r#""assertion failed: n < crate::LIMIT""#))
        .expect("default message");
    assert_eq!(message.step.contribution, Contribution::Message);
    assert_eq!(
        uses(source.find("ok), ").expect("explicit operand")),
        [("ok", Contribution::Capture("v".into()))]
    );
    let forwarded = view
        .uses("lib.rs", 0, source.find("ok)\n").expect("checked operand"))
        .next()
        .expect("forwarded condition");
    assert_eq!(forwarded.span.context, 0);
    let usage = forwarded.range.start;
    assert!(facts.local_visible(0, text.find("ok: bool").expect("parameter"), usage));
    let generated = text.rfind("let ok").expect("generated binding") + 4;
    assert_eq!(view.origin("lib.rs", generated).expect("template").step.call, 6);
    assert!(!facts.local_visible(0, generated, usage));
}

/// `format_args!` keeps each operand as an expression. Each name that the format string takes from its scope becomes
/// a named argument with the context and the bytes of the literal. An opaque call would hide the nested call and the
/// use of each local. The context of the operation would bind the `x` of the template in `pass!`.
#[test]
#[expect(
    clippy::literal_string_with_formatting_args,
    reason = "each literal is the format string of a macro in the source"
)]
fn format_operands() {
    let source = r#"
        #[rustc_builtin_macro(format_args)] macro_rules! text { ($($t:tt)*) => {()} }
        #[rustc_builtin_macro(format_args_nl)] macro_rules! line { ($($t:tt)*) => {()} }
        macro_rules! next { ($v:expr) => { $v + 1 } }
        macro_rules! own { ($v:expr) => {{ let x = 2; text!("{x} {}", $v); }} }
        macro_rules! pass { ($f:expr) => {{ let x = 3; text!($f); }} }
        fn f(x: u8, w: usize, p: usize, r#type: u8) {
            text!("{x:w$.p$} {y} {}", next!(x), y = next!(1),);
            line!("{type}");
            own!(x);
            pass!("<{x}>");
        }
    "#;
    let view = expand(source, Edition::E2024);
    assert_eq!(view.gaps(), &[]);
    let calls = view.calls().iter().map(|c| (c.name.as_str(), c.parent));
    assert_eq!(
        calls.collect::<Vec<_>>(),
        [
            ("text", None),
            ("next", Some(0)),
            ("next", Some(0)),
            ("line", None),
            ("own", None),
            ("text", Some(4)),
            ("pass", None),
            ("text", Some(6)),
        ]
    );
    let facts = view.facts();
    let text = str::from_utf8(facts.files().next().expect("file").1.source()).expect("text");
    let dense = text.split_whitespace().collect::<String>();
    // Parentheses show the groups of the macro results and captures. A captured literal has none.
    let body = r#"{k#format_args("{x:w$.p$}{y}{}",((x)+1),y=(1+1),x=x,p=p,w=w);
        k#format_args_nl("{type}",r#type=r#type);
        {letx=2;k#format_args("{x}{}",(x),x=x);};
        {letx=3;k#format_args("<{x}>",x=x);};}"#;
    assert!(dense.ends_with(&body.split_whitespace().collect::<String>()), "{text}");

    // Each macro definition also holds its `let x`.
    let bindings = [
        text.find("x: u8").expect("parameter"),
        text.rfind("let x = 2").expect("own") + 4,
        text.rfind("let x = 3").expect("pass") + 4,
    ];
    for (literal, name, visible) in [
        (r#""{x:w$.p$} {y} {}""#, 2, [true, false, false]),
        (r#""{x} {}""#, 2, [false, true, false]),
        (r#""<{x}>""#, 3, [true, false, false]),
    ] {
        let at = source.find(literal).expect("literal") + name;
        let copies = view.uses("lib.rs", 0, at).collect::<Vec<_>>();
        let [string, value] = copies.as_slice() else {
            panic!("{literal}: the string and one value, found {copies:?}")
        };
        assert_eq!(text.get(string.range.clone()), Some(literal));
        assert_eq!(text.get(value.range.clone()), Some("x"));
        assert_eq!(value.span.range, at..at + 1);
        assert_eq!(value.step.contribution, Contribution::Capture("arg".into()));
        assert_eq!(
            bindings.map(|binding| facts.local_visible(0, binding, value.range.start)),
            visible,
            "{literal}"
        );
    }
}
