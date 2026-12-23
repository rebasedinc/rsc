//! A `match` with boolean arms, also below the level of `redundant_pattern_matching` at its place.
#![warn(clippy::match_like_matches_macro, clippy::match_same_arms, clippy::match_bool, clippy::redundant_pattern_matching)]
#![allow(unused, clippy::redundant_field_names)]
#[derive(Clone, Copy, PartialEq)]
enum E {
    A(u8),
    B,
    C { x: u8 },
}
enum Own {
    Some(u8),
    None,
}
fn a(e: E, o: Option<u8>, r: &Option<u8>, s: &str) -> bool {
    let _a = match e {
        E::A(_) => true,
        _ => false,
    };
    let _b = match e {
        E::A(_) => false,
        _ => true,
    };
    let _c = match e {
        E::A(_) => true,
        E::B => true,
        _ => false,
    };
    let _d = match e {
        E::A(_) => true,
        E::B => false,
        _ => false,
    };
    let _e = match e {
        E::A(x) if x > 3 => true,
        _ => false,
    };
    let _f = match e {
        E::A(x) if x > 3 => true,
        E::B => true,
        _ => false,
    };
    let _g = match o {
        Some(_) => true,
        _ => false,
    };
    let _h = match o {
        Some(x) => true,
        _ => false,
    };
    let _i = match o {
        Some(1 | 2) => true,
        _ => false,
    };
    let _j = match &o {
        Some(1) => true,
        _ => false,
    };
    let _k = match &r {
        Some(1) => true,
        _ => false,
    };
    let _k2 = match &(r) {
        Some(1) => true,
        _ => false,
    };
    let _k3 = match (&r) {
        Some(1) => true,
        _ => false,
    };
    let _l = match e {
        // a comment
        E::A(_) => true,
        _ => false,
    };
    let _m = match e {
        E::A(_) => {
            true
        }
        _ => {
            false
        }
    };
    let _n = match e {
        #[allow(unused)]
        E::A(_) => true,
        _ => false,
    };
    let _o = match e {
        #[allow(unused)]
        E::A(_) => true,
        E::B => true,
        _ => false,
    };
    let _p = match e {
        E::A(_) => true,
        E::B => true,
        E::C { x: 3 } => true,
        #[allow(unused)]
        _ => false,
    };
    let _q = match e {
        E::A(_) | E::B => true,
        E::C { .. } => false,
    };
    let _r = match s {
        "a" => true,
        "b" | "c" => true,
        _ => false,
    };
    let _s = match (s, o) {
        ("a", _) => true,
        (_, Some(_)) => true,
        _ => false,
    };
    match e {
        E::B => true,
        _ => false,
    }
}
fn b(e: E, o: Option<u8>, r: &Option<u8>, own: Own) -> bool {
    let _a = if let E::A(_) = e { true } else { false };
    let _b = if let E::A(_) = e { false } else { true };
    let _c = if let Some(_) = o { true } else { false };
    let _d = if let Some(1) = &r { true } else { false };
    let _e = if let Some(1) = o {
        // comment
        true
    } else {
        false
    };
    let _f = if e == E::B {
        false
    } else if let E::A(_) = e {
        true
    } else {
        false
    };
    let _g = if let E::A(_) = e { true } else { true };
    let _h = if let E::A(_) = e
        && o.is_some()
    {
        true
    } else {
        false
    };
    let _i = if let Own::Some(_) = own { true } else { false };
    let _j = if let Some(3) | None = o { { true } } else { false };
    if let E::B = e {
        true
    } else {
        false
    }
}
#[allow(clippy::redundant_pattern_matching)]
fn c(o: Option<u8>) -> bool {
    let _a = match o {
        Some(_) => true,
        _ => false,
    };
    if let Some(_) = o { true } else { false }
}
mod m {
    #![allow(clippy::redundant_pattern_matching)]
    pub fn c(o: Option<u8>) -> bool {
        match o {
            Some(_) => true,
            _ => false,
        }
    }
}
fn d(o: Option<Option<u8>>) -> bool {
    let _g = match o {
        Some(x) if let Some(3) = x => true,
        _ => false,
    };
    let _h = match o {
        Some(x) if x.is_some() && let Some(3) = x => true,
        _ => false,
    };
    let _i = match o {
        Option::Some(_) => true,
        _ => false,
    };
    let _j = match o {
        Some(Some(_)) => true,
        _ => false,
    };
    let _k = match o {
        Some(..) => true,
        _ => false,
    };
    let _l = match o {
        x => true,
        _ => false,
    };
    let _m = match o {
        None => false,
        x => true,
    };
    let _n = match o.map(|x| match x {
        Some(3) => true,
        _ => false,
    }) {
        Some(true) => true,
        _ => false,
    };
    true
}
const K: bool = match Some(3u8) {
    Some(3) => true,
    _ => false,
};
const L: bool = if let Some(3) = Some(3u8) { true } else { false };
fn e(x: u8) -> bool {
    match x {
        1 => true,
        2 => true,
        3 => true,
        _ => false,
    }
}
fn f(x: u8) -> bool {
    match x {
        1 if x > 0 => true,
        _ => false,
    }
}
fn g(x: u8) -> bool {
    matches!(x, 1) || match x { 3 => true, _ => false } && match x { 4 => false, _ => true }
}
fn h(x: Result<u8, u8>) -> bool {
    match x {
        Ok(_) => true,
        _ => false,
    }
}
fn i(x: Result<u8, u8>) -> bool {
    match x {
        | Ok(3) | Err(4) => true,
        _ => false,
    }
}
fn k(x: u8) -> bool {
    !match x {
        1 => true,
        _ => false,
    }
}
fn l(x: u8) -> impl Fn(u8) -> bool {
    move |y| match y {
        1 => true,
        _ => false,
    }
}
