use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, disallowed: &[&str], minor: u32, complexity: usize) {
    for f in items(root).filter(|f| function(*f)) {
        for n in f.descendants() {
            let s = src(n);
            if n.kind() == N::Expression && s.starts_with("println!(") && disallowed.contains(&"std::println") {
                out.add(
                    "clippy::disallowed_macros",
                    "use of a disallowed macro `std::println`",
                    n.range(),
                );
            }
            if n.kind() == N::Postfix {
                if let Some(key) = s.strip_suffix(".start")
                    && ty(f, key).is_some_and(|t| t.starts_with("std::ops::Range<"))
                    && disallowed.contains(&"std::ops::Range::start")
                {
                    out.add(
                        "clippy::disallowed_fields",
                        "use of a disallowed field `std::ops::Range::start`",
                        n.range().end - 5..n.range().end,
                    );
                }
                if method(n, "sum").is_some()
                    && disallowed.contains(&"std::iter::Iterator::sum")
                    && let Some(r) = token(n, "sum")
                {
                    out.add(
                        "clippy::disallowed_methods",
                        "use of a disallowed method `std::iter::Iterator::sum`",
                        r,
                    );
                }
                if let Some(v) = method(n, "is_some_and")
                    && minor < 70
                    && ty(f, src(v)).is_some_and(|t| t.starts_with("Option<"))
                {
                    out.add("clippy::incompatible_msrv",format!("current MSRV (Minimum Supported Rust Version) is `1.{minor}.0` but this item is stable since `1.70.0`"),v.range().end+1..n.range().end);
                }
            }
            if n.kind() == N::Path
                && s.starts_with("std::collections::HashMap::<")
                && s.ends_with("::new")
                && disallowed.contains(&"std::collections::HashMap")
            {
                out.add(
                    "clippy::disallowed_types",
                    "use of a disallowed type `std::collections::HashMap`",
                    n.range().start..n.range().end - 5,
                );
            }
        }
        let score = 1 + nodes(f, N::Condition).count();
        if score > complexity
            && let Some(r) = ident(f)
        {
            out.add(
                "clippy::cognitive_complexity",
                format!("the function has a cognitive complexity of ({score}/{complexity})"),
                r,
            );
        }
    }
}
