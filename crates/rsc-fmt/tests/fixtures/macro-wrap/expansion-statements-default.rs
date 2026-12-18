macro_rules! install {
    ($cmd:expr, $value:expr) => {{
        $cmd.install($value);
        Location::caller()
    }};
}
macro_rules! create_case {
    ($name:ident, $arg:ident) => {
        #[test]
        fn $name() {
            assert_eq!(parse($arg), 3);
        }
    };
}
macro_rules! parse_if {
    ($left:expr, $right:expr) => {
        let diff = if $left > $right {
            $left - $right
        } else {
            $right - $left
        };
        assert!(diff < $crate::limit());
    };
}
macro_rules! guarded { ($name:expr) => { $crate::time!($crate::default_logger!() => $name) }; }
macro_rules! collide { ($name:ident) => { let zname = $name; log(zname); }; }
macro_rules! repeat { ($($x:expr),*) => { $(use_value($x);)* }; }
macro_rules! literal {
    ($name:ident) => {
        let value = $name;
        log("$name", value);
    };
}
macro_rules! label { ($name:ident) => { let value = $name; log("zname", value); }; }
macro_rules! generate { ($id:ident $path:tt) => { mod $id { component::bindgen!(in $path); } }; }
macro_rules! register { ($flag:ty) => { inventory::submit! { FeatureFlagDescriptor { name: <$flag>::NAME, description: <$flag>::DESCRIPTION, default: <$flag>::DEFAULT, } } }; }
macro_rules! snapshot { ($expr:expr, @$snapshot:literal) => {{ let text = format!("{}", $expr); snapshot!(text, @$snapshot); }}; }
