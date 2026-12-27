//! The text of definitions and types.

use crate::store::*;

/// Each name of a public item of another crate, with the module that gives it the shortest path, in the order of the
/// items. The shortest path of an item comes first.
#[derive(Debug, Default)]
pub(crate) struct Paths(pub(crate) Vec<(D, D, S)>);

impl Paths {
    /// The names of the shortest path to a definition. One without a path has only its own name.
    pub(crate) fn to<'s>(&self, s: &'s Store, mut d: D) -> Vec<&'s str> {
        let mut out = Vec::new();
        let last = |d| {
            self.0
                .get(self.0.partition_point(|path| path.0 < d))
                .filter(|path| path.0 == d)
        };
        // A module has a shorter path than its items.
        while let Some((_, module, name)) = last(d) {
            out.push(s.names.text(*name));
            d = *module;
        }
        out.push(s.text(d));
        out.reverse();
        out
    }
}

impl Store {
    /// The path of a definition. One of the crate itself has its name and the place of that name, because two of them
    /// can have one name.
    #[must_use]
    pub fn path_of(&self, d: D) -> String {
        let (def, name) = (self.def(d), self.text(d));
        match def.kind {
            Kind::Impl if def.ty == NO => "impl".into(),
            Kind::Impl => self.head(def.ty, &|d| self.path_of(d)),
            Kind::Opaque if def.parent != NO && self.kind(def.parent) == Kind::Opaque => self.path_of(def.parent),
            Kind::Opaque => format!("{}::impl", self.path_of(def.parent)),
            _ if def.flags & LOCAL != 0 => format!("{name}@{}", def.place),
            _ if def.parent == NO => name.into(),
            _ => format!("{}::{name}", self.path_of(def.parent)),
        }
    }

    /// The names from the root of a crate to a definition, as rustc prints its path without generic arguments. An impl
    /// has the names of its type, when both stand in one module.
    #[must_use]
    pub fn names_to(&self, d: D) -> String {
        let def = self.def(d);
        match def.kind {
            Kind::Impl if def.ty == NO => "?".into(),
            Kind::Impl if self.t.kind(def.ty) == K::Adt && self.def(self.t.def(def.ty)).parent == def.parent => {
                self.names_to(self.t.def(def.ty))
            }
            Kind::Impl => format!(
                "{}::<impl {}>",
                self.names_to(def.parent),
                self.show(def.ty, &|d| self.names_to(d))
            ),
            _ if def.parent == NO => self.text(d).into(),
            _ => format!("{}::{}", self.names_to(def.parent), self.text(d)),
        }
    }

    /// The start of the text of a term, without its terms. `name` gives the name of a definition.
    pub fn head(&self, t: T, name: &dyn Fn(D) -> String) -> String {
        let first = || self.t.def(t);
        let one_of = |other: &str, one: &str| if first() == 1 { one } else { other }.to_owned();
        match self.t.kind(t) {
            K::Prim => PRIMS[first() as usize].into(),
            K::Param => match self.names.text(self.t.word(t, 1)) {
                hidden if hidden.starts_with("impl ") => format!("impl#{}", first()),
                name => name.into(),
            },
            K::Var => "_".into(),
            K::Adt | K::Alias | K::Is | K::Gives => name(first()),
            K::Ref => one_of("&", "&mut "),
            K::Ptr => one_of("*const ", "*mut "),
            K::Slice | K::Array => "[".into(),
            K::Tuple => "(".into(),
            K::FnDef => format!("fn {}", name(first())),
            K::FnPtr => one_of("fn(", "unsafe fn("),
            K::Closure => format!("{{closure@{}}}", first()),
            K::Dyn => "dyn ".into(),
            K::This => "Self".into(),
            K::Val => self.t.number_of(t).unwrap_or(0).to_string(),
            K::Error => "?".into(),
        }
    }

    /// The text of a term. `name` gives the name of a definition. An unknown part is `?`.
    pub fn show(&self, t: T, name: &dyn Fn(D) -> String) -> String {
        if t == NO {
            return "?".into();
        }
        let head = self.head(t, name);
        let mut parts: Vec<String> = self.t.args(t).iter().map(|a| self.show(*a, name)).collect();
        match self.t.kind(t) {
            K::Ref | K::Ptr => head + &parts[0],
            K::Slice | K::Array => head + &parts.join("; ") + "]",
            K::Tuple if parts.len() == 1 => head + &parts[0] + ",)",
            K::Tuple => head + &parts.join(", ") + ")",
            K::FnPtr => {
                let output = parts.remove(0);
                let output = if output == "()" {
                    output
                } else {
                    format!(" -> {output}")
                };
                head + &parts.join(", ") + ")" + output.trim_start_matches("()")
            }
            K::Dyn => {
                parts.sort();
                head + &parts.join(" + ")
            }
            K::Gives => format!("{head}<{}> = {}", parts[1..].join(", "), parts[0]),
            _ if parts.is_empty() => head,
            _ => format!("{head}<{}>", parts.join(", ")),
        }
    }
}
