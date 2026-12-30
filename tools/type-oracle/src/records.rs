//! Compares the record of each library of a run with what rustc reads from the metadata of that library. The facts of a
//! definition are lines of text, where `?` stands for an unknown part.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{MAIN_SEPARATOR, Path},
};

use rsc_analysis::store::{
    AUTO, D, DEFAULT, HIDDEN, K, Kind, LIFETIME, METHOD, NEGATIVE, NO, PACKING, PUBLIC, Places, RESTRICTED, Store, T,
    TUPLE, Terms, UNIT, UNSTABLE,
};
use rsc_resolve::expand::OUT_DIR;
use rustc_middle::ty::TyCtxt;
use rustc_span::{RemapPathScopeComponents, Span};

use crate::{EXACT, NONE, PART, Report, WRONG, record::Writer};

/// The flags of a definition that both sides have.
const FLAGS: u32 = METHOD
    | TUPLE
    | UNIT
    | NEGATIVE
    | AUTO
    | PUBLIC
    | DEFAULT
    | UNSTABLE
    | HIDDEN
    | (3 * LIFETIME)
    | PACKING
    | RESTRICTED;

/// Compares each definition of each library. `library` is the record of the standard library.
pub(crate) fn compare(tcx: TyCtxt<'_>, library: &[u8]) -> Result<Report, String> {
    let mut writer = Writer::new(tcx, |_, _| None);
    writer.record();
    let mut own = Store::read(library).map_err(|e| e.to_string())?;
    let first = own.count();
    let mut roots = Vec::new();
    for krate in tcx.crates(()) {
        let path = tcx
            .used_crate_source(*krate)
            .paths()
            .next()
            .ok_or("a crate has no file")?;
        let path = fs::canonicalize(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let record = path.with_extension("types");
        // The standard library and a crate of procedural macros have no record.
        if record.exists() {
            let root = own.load(&record.to_string_lossy(), &mut |p| fs::read(p).ok());
            let root = root.map_err(|e| format!("{}: {e}", record.display()))?;
            roots.push((root, writer.def(krate.as_def_id())));
        }
    }
    roots.sort_unstable();
    let mut places = HashMap::new();
    for (root, _) in &roots {
        let name = own.recorded(*root).0;
        let path = Path::new(own.names.text(name)).with_extension("places");
        let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let note = Places::read(bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        places.insert(name, note);
    }
    let spans: Vec<Option<Span>> = (0..writer.store.count()).map(|d| writer.span(d)).collect();
    let (rustc, mut report) = (&mut writer.store, Report::default());
    let known: HashMap<D, String> = roots.iter().map(|(_, b)| (*b, rustc.path_of(*b))).collect();
    let named = reach(rustc, roots.iter().map(|r| r.1));
    let mut keys: HashMap<String, Vec<D>> = HashMap::new();
    for b in 0..rustc.count() {
        if known.contains_key(&root(rustc, b)) {
            keys.entry(key(rustc, b)).or_default().push(b);
        }
    }
    let mut paired = HashSet::new();
    let all = (first..own.count()).map(|a| (key(&mut own, a), a));
    let mut all: Vec<(bool, String, D)> = all.map(|(name, a)| (name.contains('?'), name, a)).collect();
    // An impl with an unknown part takes only what the others leave.
    all.sort_unstable();
    for (vague, name, a) in all {
        let krate = &known[&roots[roots.partition_point(|(root, _)| *root <= a) - 1].1];
        let mut same: Vec<D> = keys.get(&name).cloned().unwrap_or_default();
        if same.is_empty() && vague {
            let all = keys.iter().filter(|(theirs, _)| fits(&name, theirs));
            same = all.flat_map(|(_, all)| all.iter().copied()).collect();
        }
        // rustc has no alias that only types name, because it replaces each one. Nobody reads the names of a private module.
        if same.is_empty() && free(&own, a) || own.def(a).kind == Kind::Mod && !same.iter().any(|b| named.contains(b)) {
            paired.extend(same);
            continue;
        }
        let (record, row) = own.recorded(a);
        let ours = places[&record].find(row);
        let theirs = |b: D| spot(tcx, (*spans.get(b as usize)?)?);
        let moved = |b| match (ours, theirs(b)) {
            (Some((path, at)), Some((file, byte))) => {
                at != byte || !file.ends_with(path.strip_prefix(OUT_DIR).unwrap_or(path))
            }
            (ours, theirs) => ours.is_some() || theirs.is_some(),
        };
        let facts = facts(&mut own, a);
        let all = same
            .into_iter()
            .map(|b| (differ(&facts, self::facts(rustc, b)), moved(b), b));
        let ((class, text), moved, b) = all
            .min()
            .unwrap_or(((WRONG, "rustc has no such definition".into()), true, NO));
        paired.insert(b);
        // A type can have several inherent impls.
        if b != NO
            && let Some(rest) = keys.get_mut(&key(rustc, b))
        {
            rest.retain(|other| *other != b);
        }
        if b != NO && !vague {
            let class = match ours {
                _ if !moved => EXACT,
                None => NONE,
                Some(_) => WRONG,
            };
            report.add(krate, "places", class, || format!("{name}\t{ours:?} {:?}", theirs(b)));
        }
        // Nothing shows which impl of rustc has the unknown part.
        let class = if vague { class.min(PART) } else { class };
        report.add(krate, "items", class, || format!("{name}\t{text}"));
    }
    for b in named.difference(&paired) {
        // No stable code asks for an unstable trait.
        let of = Some(rustc.def(*b)).filter(|def| def.kind == Kind::Impl && def.of != NO);
        if let Some(krate) = known
            .get(&root(rustc, *b))
            .filter(|_| of.is_none_or(|def| stable(rustc, def.of)))
        {
            let text = || format!("{}\tthe record has no such definition", key(rustc, *b));
            report.add(krate, "items", NONE, text);
        }
    }
    Ok(report)
}

/// The path of the file of a span, with the `/` of a record on each host, and its first byte there.
fn spot(tcx: TyCtxt<'_>, span: Span) -> Option<(String, usize)> {
    let map = tcx.sess.source_map();
    let file = Some(map.lookup_source_file(span.lo())).filter(|_| !span.is_dummy())?;
    let path = file.name.display(RemapPathScopeComponents::DIAGNOSTICS).to_string();
    let at = file.original_relative_byte_pos(span.lo()).0 as usize;
    Some((path.replace(MAIN_SEPARATOR, "/"), at))
}

fn root(s: &Store, d: D) -> D {
    std::iter::successors(Some(d), |d| Some(s.def(*d).parent).filter(|up| *up != NO))
        .last()
        .unwrap_or(d)
}

/// The path of a definition. rustc puts an item of a block below its function or its constant, and a record puts it below
/// the module.
fn path(s: &Store, d: D) -> String {
    let (kind, mut up) = (s.def(d).kind, s.def(d).parent);
    if up == NO || matches!(kind, Kind::Impl | Kind::Opaque) {
        return s.path_of(d);
    }
    if matches!(s.def(up).kind, Kind::Fn | Kind::Const | Kind::Static | Kind::Other) {
        while s.def(up).kind != Kind::Mod {
            up = s.def(up).parent;
        }
    }
    format!("{}::{}", path(s, up), name(s, d))
}

fn show(s: &Store, t: T) -> String {
    s.show(t, &|d| path(s, d))
}

fn name(s: &Store, d: D) -> &str {
    let name = s.def(d).name;
    if name == NO { "" } else { s.names.text(name) }
}

/// The namespace and the path of a definition. An impl has the text of its trait clause or of its type.
fn key(s: &mut Store, d: D) -> String {
    let def = *s.def(d);
    let space = match def.kind {
        Kind::Impl => {
            let head = expand(s, if def.of == NO { def.ty } else { def.of }, None);
            return format!("impl {}", show(s, head));
        }
        _ if def.parent != NO && s.def(def.parent).kind == Kind::Impl => {
            return format!("{}::{}", key(s, def.parent), name(s, d));
        }
        Kind::Macro => "macro",
        Kind::Fn | Kind::Const | Kind::Static | Kind::Variant | Kind::Field => "value",
        _ => "type",
    };
    format!("{space} {}", path(s, d))
}

/// Whether a clause names a stable trait.
fn stable(s: &Store, clause: T) -> bool {
    s.t.kind(clause) != K::Is || s.def(s.t.def(clause)).flags & UNSTABLE == 0
}

/// Whether a definition is an alias of a module or a block, which rustc replaces by its type.
fn free(s: &Store, d: D) -> bool {
    let def = s.def(d);
    let up = Some(def.parent).filter(|up| *up != NO).map(|up| s.def(up).kind);
    def.kind == Kind::Type && !matches!(up, Some(Kind::Trait | Kind::Impl))
}

/// The term without the aliases that rustc replaces, and with these arguments for its parameters.
fn expand(s: &mut Store, t: T, by: Option<&[T]>) -> T {
    let (kind, args) = (s.t.kind(t), s.t.args(t).to_vec());
    if let (K::Param, Some(by)) = (kind, by) {
        return by.get(s.t.def(t) as usize).copied().unwrap_or(Terms::ERROR);
    }
    if args.is_empty() && kind != K::Alias {
        return t;
    }
    let args: Vec<T> = args.into_iter().map(|t| expand(s, t, by)).collect();
    if kind == K::Alias && free(s, s.t.def(t)) {
        let ty = s.def(s.t.def(t)).ty;
        return if ty == NO {
            Terms::ERROR
        } else {
            expand(s, ty, Some(&args))
        };
    }
    let raw = if matches!(kind, K::Slice | K::Array | K::Tuple | K::Dyn) {
        None
    } else {
        Some(s.t.def(t))
    };
    s.t.make(kind, raw.as_slice(), &args)
}

/// The facts of a definition, one line for each. Two equal clauses are one fact.
fn facts(s: &mut Store, d: D) -> Vec<String> {
    let def = *s.def(d);
    let up = Some(def.parent).filter(|up| *up != NO).map(|up| *s.def(up));
    let in_trait = up.is_some_and(|up| up.kind == Kind::Trait);
    let in_impl = up.is_some_and(|up| up.kind == Kind::Impl && up.of != NO);
    let flags = match def.kind {
        Kind::Mod => 0,
        // No name leads to them, and nobody reads the number of their lifetimes.
        Kind::Impl | Kind::Opaque => def.flags & FLAGS & !(3 * LIFETIME | HIDDEN),
        // A module gives only a public macro.
        Kind::Macro => def.flags & FLAGS & !PUBLIC,
        // Only a trait can leave out a value, and its impls have its visibility.
        _ => def.flags & FLAGS & !if in_trait { 0 } else { DEFAULT } & !if in_impl { PUBLIC } else { 0 },
    };
    let mut out = vec![format!("{:?} with the flags {flags:x}", def.kind)];
    let mut terms = vec![("type".to_owned(), def.ty)];
    for (i, [name, flag, default]) in (def.before..).zip(s.list(def.generics).as_chunks().0) {
        let name = if *flag == 2 { "impl" } else { s.names.text(*name) };
        // A constant has the number of its type.
        let kind = if *flag == 1 {
            "1 ?".into()
        } else {
            format!("{} {}", flag & 3, flag >> 2)
        };
        out.push(format!("parameter {i} {name} {kind}"));
        // The impl of a derive has the list of its type, and nobody reads a default there.
        terms.extend((def.kind != Kind::Impl).then(|| (format!("default of parameter {i}"), *default)));
    }
    // rustc counts the supertraits among the clauses of a trait too.
    let bounds = s.list(def.bounds);
    let clauses = s
        .list(def.clauses)
        .iter()
        .filter(|c| def.kind != Kind::Trait || !bounds.contains(c));
    terms.extend(clauses.map(|t| ("where".to_owned(), *t)));
    terms.extend(bounds.iter().map(|t| ("bound".to_owned(), *t)));
    for (title, t) in terms {
        if t != NO && stable(s, t) {
            let t = expand(s, t, None);
            out.push(format!("{title} {}", show(s, t)));
        }
    }
    let items = s.list(def.items).to_vec();
    match def.kind {
        Kind::Mod => {
            for [name, d] in items.as_chunks().0 {
                out.push(format!("name {} {}", s.names.text(*name).to_owned(), key(s, *d)));
            }
        }
        Kind::Impl => {}
        _ => out.extend(items.into_iter().map(|d| format!("item {}", key(s, d)))),
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Whether a line can be another one that has more known parts.
fn fits(line: &str, other: &str) -> bool {
    let mut parts = line.split('?');
    let first = parts.next().and_then(|first| other.strip_prefix(first));
    first.is_some_and(|rest| {
        parts
            .try_fold(rest, |rest, part| Some(rest.split_once(part)?.1))
            .is_some()
    })
}

/// The class of a definition with these facts, and each line that has no equal one.
fn differ(own: &[String], rustc: Vec<String>) -> (usize, String) {
    let (mut class, mut out, mut left) = (EXACT, Vec::new(), HashMap::<String, usize>::new());
    rustc.into_iter().for_each(|line| *left.entry(line).or_default() += 1);
    let mut rest = Vec::new();
    for line in own {
        match left.get_mut(line).filter(|n| **n > 0) {
            Some(n) => *n -= 1,
            None => rest.push(line),
        }
    }
    let mut left: Vec<String> = left.into_iter().flat_map(|(line, n)| vec![line; n]).collect();
    left.sort_unstable();
    for line in rest {
        let pair = left.iter().position(|other| fits(line, other) || fits(other, line));
        class = class.max(if pair.is_some() { PART } else { WRONG });
        out.push(format!("rsc `{line}`"));
        out.extend(pair.map(|i| format!("rustc `{}`", left.remove(i))));
    }
    class = class.max(if left.is_empty() { EXACT } else { PART });
    out.extend(left.into_iter().map(|line| format!("only rustc `{line}`")));
    (class, out.join(", "))
}

/// The definitions that some terms name.
fn named(s: &Store, mut open: Vec<T>) -> impl Iterator<Item = D> {
    std::iter::from_fn(move || {
        while let Some(t) = open.pop() {
            if t == NO {
                continue;
            }
            open.extend(s.t.args(t));
            if matches!(s.t.kind(t), K::Adt | K::FnDef | K::Alias | K::Is | K::Gives) {
                return Some(s.t.def(t));
            }
        }
        None
    })
}

/// The definitions that a record needs: the public names from these roots, each impl for them, and what these name.
fn reach(s: &Store, roots: impl Iterator<Item = D>) -> HashSet<D> {
    let library = |d: &D| ["alloc", "core", "proc_macro", "std", "test"].contains(&name(s, root(s, *d)));
    let mut out: HashSet<D> = (0..s.count()).filter(library).collect();
    let mut open: Vec<D> = roots.collect();
    let mut impls: Vec<D> = (0..s.count()).filter(|d| s.def(*d).kind == Kind::Impl).collect();
    loop {
        while let Some(d) = open.pop() {
            if !out.insert(d) {
                continue;
            }
            let (def, items) = (s.def(d), s.list(s.def(d).items));
            match def.kind {
                Kind::Mod => open.extend(items.as_chunks().0.iter().map(|[_, d]| *d)),
                // The trait gives its functions and constants, and no other crate can name a private item.
                Kind::Impl if def.of == NO => open.extend(items.iter().filter(|d| s.def(**d).flags & PUBLIC != 0)),
                Kind::Impl => open.extend(items.iter().filter(|d| s.def(**d).kind == Kind::Type)),
                _ => open.extend(items),
            }
            let of = if def.kind == Kind::Impl { def.of } else { NO };
            open.extend(named(
                s,
                [&[def.ty, of], s.list(def.clauses), s.list(def.bounds)].concat(),
            ));
        }
        let before = impls.len();
        impls.retain(|d| {
            let def = s.def(*d);
            let useful = named(s, vec![if def.of == NO { def.ty } else { def.of }]).all(|d| out.contains(&d));
            open.extend(useful.then_some(*d));
            !useful
        });
        if impls.len() == before {
            return out;
        }
    }
}
