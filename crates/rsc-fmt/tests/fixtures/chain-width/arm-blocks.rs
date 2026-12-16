macro_rules! find {
    ($v:expr) => {{
        $crate::find!("src", $v)
    }};
    ($p:expr, $v:expr) => {{
        let name = make();
        $crate::func(name, $p, $v)
    }};
}
