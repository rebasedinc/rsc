macro_rules! pick {
    ($x:expr) => {{
        bitcast!($x.bits())
    }};
    ($val:expr, $shift:expr, $mask:expr) => {{
        ($val & $mask) << $shift
    }};
}
macro_rules! scope {
    ($parent:expr => $name:expr) => {{
        $crate::scoped_logger($parent, $name)
    }};
    ($name:expr) => {
        $crate::scoped!($crate::default_logger!() => $name)
    };
}
