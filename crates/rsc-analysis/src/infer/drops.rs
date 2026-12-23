//! What the drop of a value does, and whether a value can borrow.

use super::*;

/// The most types that one answer reads.
const TYPES: usize = 256;

impl Typed<'_, '_> {
    /// Whether the drop of a value of this type does more than free memory, so that its time can matter, such as the
    /// drop of a guard. A standard owner only frees memory, so its arguments decide. `None` when a part of the type
    /// that decides is unknown.
    #[must_use]
    pub fn ordered_drop(&self, ty: &Ty) -> Option<bool> {
        self.drops(ty, false)
    }

    /// Whether the compiler counts the drop of a value of this type as an effect: as `ordered_drop`, and also the drop
    /// of a `HashSet`.
    #[must_use]
    pub fn significant_drop(&self, ty: &Ty) -> Option<bool> {
        self.drops(ty, true)
    }

    fn drops(&self, ty: &Ty, sets: bool) -> Option<bool> {
        self.search(ty, |ty| match ty {
            Ty::Ref(..) | Ty::Std("ManuallyDrop", _) => Ok(Vec::new()),
            _ if self.copy(ty) => Ok(Vec::new()),
            Ty::Param(_) | Ty::Std("File" | "TcpStream" | "Waker", _) => Err(Some(true)),
            guard if guards(guard) => Err(Some(true)),
            Ty::Std("HashSet", _) if sets => Err(Some(true)),
            Ty::Local(..) if self.types.implements(ty, "ops::Drop") => Err(Some(true)),
            Ty::Unknown | Ty::Std("Iterator", _) => Err(None),
            other => Ok(self.types.inside(other)),
        })
    }

    /// Whether code can change a value of this type through a shared reference, because a cell or a lock is a part of
    /// it. A part behind a pointer does not count. `None` when a part of the type is unknown.
    #[must_use]
    pub fn interior(&self, ty: &Ty) -> Option<bool> {
        self.search(ty, |ty| match ty {
            Ty::Param(_) | Ty::Std("Cell" | "RefCell" | "Mutex" | "RwLock", _) => Err(Some(true)),
            Ty::Unknown | Ty::Std("Iterator" | "Entry", _) => Err(None),
            Ty::Std("Option" | "Result" | "Cow" | "ManuallyDrop" | "MaybeUninit", parts) => Ok(parts.clone()),
            Ty::Ref(..) | Ty::Std(..) => Ok(Vec::new()),
            other => Ok(self.types.inside(other)),
        })
    }

    // Whether a type or a part of it has a property. `step` gives the answer for one type, or the parts that decide.
    fn search(&self, ty: &Ty, step: impl Fn(&Ty) -> Result<Vec<Ty>, Option<bool>>) -> Option<bool> {
        // A type that is in work gives nothing new, so a recursive type ends here.
        let mut seen = vec![ty.clone()];
        let mut unknown = false;
        let mut at = 0;
        while let Some(ty) = seen.get(at).cloned() {
            at += 1;
            if at > TYPES {
                return None;
            }
            match step(&ty) {
                Ok(parts) => {
                    for part in parts {
                        if !seen.contains(&part) {
                            seen.push(part);
                        }
                    }
                }
                Err(None) => unknown = true,
                Err(answer) => return answer,
            }
        }
        (!unknown).then_some(false)
    }

    /// Whether a type names a lifetime: a reference, a type of the crate with a lifetime parameter, or a type with such
    /// an argument. The analysis does not read `'static`, so it counts as a lifetime. `None` when a part of the type is
    /// unknown.
    #[must_use]
    pub fn borrows(&self, ty: &Ty) -> Option<bool> {
        self.types.borrows(ty, DEPTH)
    }
}

impl Types<'_> {
    // The types in a type: its elements, its arguments, or the type of each field of a type of the crate, also of each
    // variant of an enum. The drop of a union runs no code of its fields.
    fn inside(&self, ty: &Ty) -> Vec<Ty> {
        let (file, start, args, item) = match ty {
            Ty::Ref(_, inner) | Ty::Slice(inner) | Ty::Array(inner, _) => return vec![(**inner).clone()],
            Ty::Tuple(parts) | Ty::Std(_, parts) => return parts.clone(),
            Ty::Local(file, start, args) if let Some((_, item)) = self.declaration(ty) => (file, start, args, item),
            Ty::Local(..) | Ty::Param(_) | Ty::Unknown => return Vec::new(),
        };
        if has(item, "union") {
            return Vec::new();
        }
        let scope = Scope {
            file: *file,
            item: *start,
            own: ty.clone(),
            params: bind(&generics(item), args),
        };
        let fields = |holder: SyntaxNode<'_>| -> Vec<Ty> {
            holder
                .child_nodes()
                .filter(|c| c.kind() == N::Field)
                .map(|f| child(f, N::Type).map_or(Ty::Unknown, |t| self.lower(t, &scope, DEPTH)))
                .collect()
        };
        if has(item, "enum") {
            item.child_nodes()
                .filter(|v| v.kind() == N::Field)
                .flat_map(fields)
                .collect()
        } else {
            fields(item)
        }
    }

    fn borrows(&self, ty: &Ty, depth: usize) -> Option<bool> {
        let depth = depth.checked_sub(1)?;
        let parts = match ty {
            Ty::Ref(..) | Ty::Std("Cow", _) => return Some(true),
            guard if guards(guard) => return Some(true),
            Ty::Unknown | Ty::Std("Iterator", _) => return None,
            Ty::Param(_) => return Some(false),
            Ty::Slice(inner) | Ty::Array(inner, _) => return self.borrows(inner, depth),
            Ty::Tuple(parts) | Ty::Std(_, parts) => parts,
            Ty::Local(_, _, args) => {
                let (_, item) = self.declaration(ty)?;
                if child(item, N::Generics).is_some_and(|g| g.child_nodes().any(|p| p.kind() == N::LifetimeParameter)) {
                    return Some(true);
                }
                args
            }
        };
        let mut known = true;
        for part in parts {
            match self.borrows(part, depth) {
                Some(true) => return Some(true),
                Some(false) => {}
                None => known = false,
            }
        }
        known.then_some(false)
    }
}
