//! What the drop of a value does, whether a value can borrow, and the least size of a type.

use super::*;

/// The most types that one answer reads.
const TYPES: usize = 256;

/// The most levels of a type in its size.
const DEPTH: u8 = 16;

/// What one type says about a property of a value.
enum Part {
    /// The property holds, or it does not.
    Is(bool),
    Unknown,
    /// These parts decide.
    Of(Vec<T>),
}

impl World<'_> {
    /// The type of each field of a struct, a union or an enum with these arguments.
    fn inside(&mut self, t: T) -> Vec<T> {
        let of = self.cx.s.t.def(t);
        let variants = if self.cx.s.kind(of) == Kind::Enum {
            self.cx.s.items(of).to_vec()
        } else {
            vec![of]
        };
        let fields: Vec<D> = variants.iter().flat_map(|d| self.cx.s.items(*d)).copied().collect();
        fields.into_iter().map(|f| self.field_ty(t, f)).collect()
    }

    /// The type arguments of a type, without its constants.
    fn arguments(&self, t: T) -> Vec<T> {
        let terms = &self.cx.s.t;
        terms
            .args(t)
            .iter()
            .copied()
            .filter(|a| terms.kind(*a) != K::Val)
            .collect()
    }

    /// Whether a type implements `Drop` itself.
    fn drops(&mut self, t: T) -> Option<bool> {
        let of = self.cx.s.path("std::ops::Drop", false);
        self.holds(of, vec![t])
    }

    /// Whether rustc counts the drop of a value of this type as an effect.
    fn significant(&mut self, t: T) -> Part {
        if self.holds(self.cx.k.copy, vec![t]) == Some(true) {
            return Part::Is(false);
        }
        let of = self.cx.s.t.def(t);
        match self.cx.s.t.kind(t) {
            K::Adt if of == self.cx.s.path("std::mem::ManuallyDrop", false) => Part::Is(false),
            K::Adt if self.cx.s.flag(of, FREES) => Part::Of(self.arguments(t)),
            K::Adt => match self.drops(t) {
                Some(true) => Part::Is(true),
                None => Part::Unknown,
                // The drop of a union runs no code of its fields.
                Some(false) if self.cx.s.kind(of) == Kind::Union => Part::Is(false),
                Some(false) => Part::Of(self.inside(t)),
            },
            K::Slice | K::Array | K::Tuple => Part::Of(self.arguments(t)),
            K::Param | K::Alias | K::Dyn => Part::Is(true),
            K::Closure | K::Error => Part::Unknown,
            _ => Part::Is(false),
        }
    }
}

impl<'a> Typed<'a> {
    /// Whether a type or a part of it has a property. `step` reads one type.
    fn search(&self, ty: &Ty, step: impl Fn(&mut World<'a>, T) -> Part) -> Option<bool> {
        let mut w = self.world();
        // A type that is in work gives nothing new, so a recursive type ends here.
        let (mut seen, mut unknown, mut at) = (vec![self.types.term(&mut w, ty, self.at.d)], false, 0);
        while let Some(&t) = seen.get(at) {
            at += 1;
            match step(&mut w, t) {
                Part::Is(true) => return Some(true),
                Part::Is(false) => {}
                Part::Unknown => unknown = true,
                Part::Of(_) if at == TYPES => return None,
                Part::Of(parts) => {
                    for part in parts {
                        if !seen.contains(&part) {
                            seen.push(part);
                        }
                    }
                }
            }
        }
        (!unknown).then_some(false)
    }

    /// Whether the compiler counts the drop of a value of this type as an effect. `None` when a part of the type that
    /// decides is unknown.
    #[must_use]
    pub fn significant_drop(&self, ty: &Ty) -> Option<bool> {
        self.search(ty, World::significant)
    }

    /// Whether the drop of a value of this type does more than free memory, so that its time can matter, such as the
    /// drop of a guard, as the pinned `needs_ordered_drop` reads it.
    #[must_use]
    pub fn ordered_drop(&self, ty: &Ty) -> Option<bool> {
        if self.significant_drop(ty)? {
            let frees = ["Box", "HashSet", "Rc", "Arc", "CString", "Weak", "ArcWeak"];
            return self.search(ty, |w, t| match w.cx.s.t.kind(t) {
                K::Adt
                    if self
                        .types
                        .standard
                        .get(&w.cx.s.t.def(t))
                        .is_some_and(|name| frees.contains(name)) =>
                {
                    Part::Of(w.arguments(t))
                }
                K::Adt if w.cx.s.flag(w.cx.s.t.def(t), FREES) => Part::Of(w.arguments(t)),
                _ => w.significant(t),
            });
        }
        Some(false)
    }

    /// Whether code can change a value of this type through a shared reference, because a cell or a lock is a part of
    /// it. A part behind a pointer does not count. `None` when a part of the type is unknown.
    #[must_use]
    pub fn interior(&self, ty: &Ty) -> Option<bool> {
        let (cell, marker) = {
            let s = self.types.store();
            (
                s.path("std::cell::UnsafeCell", false),
                s.path("std::marker::PhantomData", false),
            )
        };
        self.search(ty, |w, t| match w.cx.s.t.kind(t) {
            K::Adt if w.cx.s.t.def(t) == cell => Part::Is(true),
            K::Adt if w.cx.s.t.def(t) == marker => Part::Is(false),
            K::Adt => Part::Of(w.inside(t)),
            K::Slice | K::Array | K::Tuple => Part::Of(w.arguments(t)),
            K::Param | K::Alias | K::Dyn => Part::Is(true),
            K::Closure | K::Error => Part::Unknown,
            _ => Part::Is(false),
        })
    }

    /// Whether a type names a lifetime: a reference, a type with a lifetime parameter, or a type with such an argument.
    /// The analysis does not read `'static`, so it counts as a lifetime. `None` when a part of the type is unknown.
    #[must_use]
    pub fn borrows(&self, ty: &Ty) -> Option<bool> {
        self.search(ty, |w, t| match w.cx.s.t.kind(t) {
            K::Ref => Part::Is(true),
            K::Adt if w.cx.s.lifetimes(w.cx.s.t.def(t)) > 0 => Part::Is(true),
            K::Adt | K::Slice | K::Array | K::Tuple | K::Ptr => Part::Of(w.arguments(t)),
            K::Prim | K::Param => Part::Is(false),
            _ => Part::Unknown,
        })
    }
}

/// A lower bound of the layout of a type on one target.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Size {
    /// rustc gives the type at least this size in bytes.
    pub bytes: u64,
    /// rustc gives the type at least this alignment in bytes.
    pub align: u64,
    /// False only when each bit pattern of each part is valid, so an enum around the type needs a tag of its own.
    pub niche: bool,
}

/// A type that is not known.
const UNSIZED: Size = Size {
    bytes: 0,
    align: 1,
    niche: true,
};

impl Size {
    /// Parts side by side, without padding.
    fn join(parts: impl Iterator<Item = Self>) -> Self {
        parts.fold(
            Self {
                niche: false,
                ..UNSIZED
            },
            |all, p| Self {
                bytes: all.bytes.saturating_add(p.bytes),
                align: all.align.max(p.align),
                niche: all.niche || p.niche,
            },
        )
    }

    fn padded(self) -> Self {
        Self {
            bytes: self.bytes.checked_next_multiple_of(self.align).unwrap_or(u64::MAX),
            ..self
        }
    }
}

impl<'a> Types<'a> {
    /// A lower bound of the layout of `ty` on a target with pointers of `pointer` bytes. Each unknown part counts as
    /// empty.
    #[must_use]
    pub fn size(&self, ty: &Ty, pointer: u64) -> Size {
        let mut w = self.world(NO);
        let t = self.term(&mut w, ty, NO);
        self.sized(&mut w, t, pointer, DEPTH)
    }

    /// The largest sum of the field sizes of one variant of `ty`, an enum of the crate, as the pinned
    /// `AdtVariantInfo` counts it. Each size is a lower bound.
    #[must_use]
    pub fn largest_variant(&self, ty: &Ty, pointer: u64) -> Option<u64> {
        let mut w = self.world(NO);
        let t = self.term(&mut w, ty, NO);
        let is = matches!(ty, Ty::Local(..)) && w.cx.s.t.kind(t) == K::Adt;
        if !is || w.cx.s.kind(w.cx.s.t.def(t)) != Kind::Enum {
            return None;
        }
        self.variants(&mut w, t, pointer, DEPTH)
            .iter()
            .map(|v| v.bytes)
            .max()
            .or(Some(0))
    }

    /// The fields of each variant of an enum, or of a struct, side by side.
    fn variants(&self, w: &mut World<'a>, t: T, pointer: u64, depth: u8) -> Vec<Size> {
        let of = w.cx.s.t.def(t);
        let holders = if w.cx.s.kind(of) == Kind::Enum {
            w.cx.s.items(of).to_vec()
        } else {
            vec![of]
        };
        let mut size = |d: D| {
            let fields = w.cx.s.items(d).to_vec();
            Size::join(fields.into_iter().map(|f| {
                let t = w.field_ty(t, f);
                self.sized(w, t, pointer, depth)
            }))
        };
        holders.into_iter().map(&mut size).collect()
    }

    fn sized(&self, w: &mut World<'a>, t: T, pointer: u64, depth: u8) -> Size {
        let Some(depth) = depth.checked_sub(1) else {
            return UNSIZED;
        };
        // A scalar of 64 bits has an alignment of 4 on some 32-bit targets.
        let scalar = |bytes: u64, niche| Size {
            bytes,
            align: bytes.min(pointer).max(1),
            niche,
        };
        let (kind, args) = (w.cx.s.t.kind(t), w.arguments(t));
        match kind {
            K::Prim => match PRIMS[w.cx.s.t.def(t) as usize] {
                "bool" => scalar(1, true),
                "char" => scalar(4, true),
                "isize" | "usize" => scalar(pointer, false),
                name => match name.get(1..).and_then(|bits| bits.parse::<u64>().ok()) {
                    Some(bits) => scalar(bits / 8, false),
                    None => UNSIZED,
                },
            },
            K::Ref | K::Ptr => {
                // A pointer to a slice or to a `dyn` type holds a second word.
                let mut to = args[0];
                while let Some(tail) = w.cx.tail(to) {
                    to = tail;
                }
                let wide = matches!(w.cx.s.t.kind(to), K::Slice | K::Dyn) || to == Terms::prim(STR);
                Size {
                    bytes: if wide { 2 * pointer } else { pointer },
                    ..scalar(pointer, kind == K::Ref)
                }
            }
            K::FnPtr => scalar(pointer, true),
            K::Array => {
                let element = self.sized(w, args[0], pointer, depth);
                let count = w.cx.s.t.number_of(w.cx.s.t.arg(t, 1)).unwrap_or(0);
                let bytes = element.bytes.saturating_mul(u64::try_from(count).unwrap_or(u64::MAX));
                Size {
                    bytes,
                    niche: element.niche && count > 0,
                    ..element
                }
            }
            K::Tuple => Size::join(args.into_iter().map(|a| self.sized(w, a, pointer, depth))).padded(),
            K::Adt if w.cx.s.kind(w.cx.s.t.def(t)) != Kind::Union => {
                let of = w.cx.s.t.def(t);
                let variants = self.variants(w, t, pointer, depth);
                let mut all = Size::join(variants.iter().copied());
                all.bytes = variants.iter().map(|v| v.bytes).max().unwrap_or(0);
                // A `packed` representation removes the padding.
                let packed = |a: SyntaxNode<'_>| a.kind() == N::Attribute && text(a).contains("packed");
                if self.item(of).is_some_and(|(_, item)| item.child_nodes().any(packed)) {
                    all.align = 1;
                }
                // The store does not know the valid range of a type of another crate.
                all.niche |= !w.cx.s.flag(of, LOCAL) && w.cx.s.kind(of) == Kind::Struct;
                // An enum whose fields have no niche keeps its tag beside the largest variant.
                if variants.len() > 1 {
                    all.bytes = all.bytes.saturating_add(u64::from(!all.niche));
                    all.niche = true;
                }
                all.padded()
            }
            _ => UNSIZED,
        }
    }
}
