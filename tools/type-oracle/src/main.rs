//! Compares each type that rsc-analysis states with the type that the pinned rustc gives.
//! `cargo xtask compare-types` starts this program in place of rustc for `library.rs`, then for the crates of a workspace
//! and each crate that they use. `TYPE_ORACLE` names a directory for the results of this run.
//!
//! The first crate gives `library.types`, the record of the standard library. Each other library writes its record
//! beside its metadata. rsc-analysis makes it from the source, as it does for a user. The last crate has the name
//! `records` and uses each of these libraries. There, rustc judges each definition of each record.
//!
//! `rows.tsv` gets rows with the name of a crate, the subject, and the number of answers in each [class](CLASSES).
//! `gaps.tsv` gets a line for each answer that is not exact. A wrong type is also a warning at its expression.

#![feature(rustc_private)]

extern crate rustc_attr_ir;
extern crate rustc_driver;
extern crate rustc_hir;
extern crate rustc_interface;
extern crate rustc_middle;
extern crate rustc_span;
extern crate rustc_structures;

#[path = "../../../crates/rsc-analysis/rustc/record.rs"]
mod record;
mod records;

use std::{
    collections::BTreeMap,
    env::{self, consts::DLL_EXTENSION},
    fs,
    io::Write as _,
    path::{Path, PathBuf},
};

use record::Writer;
use rsc_analysis::{
    store::{self, D, K, NO, Store, T},
    typed::{Source, Types, record},
};
use rsc_resolve::{
    Crate, Input,
    expand::{Expanded, OUT_DIR},
};
use rsc_syntax::Edition;
use rustc_driver::{Callbacks, Compilation};
use rustc_hir::{
    self as hir,
    def::Res,
    def_id::{DefId, LOCAL_CRATE},
    intravisit::{self, Visitor},
};
use rustc_interface::interface::Compiler;
use rustc_middle::{
    hir::nested_filter::OnlyBodies,
    ty::{self, TyCtxt},
};
use rustc_span::{BytePos, ExpnKind, FileName, MacroKind, Span, Symbol, edition};
use rustc_structures::CrateType;

const RUN: &str = "TYPE_ORACLE";

/// The names of the classes: rustc gives the same answer, the answer has an unknown part, there is none, or it is wrong.
const CLASSES: [&str; 4] = ["exact", "part", "none", "wrong"];
const EXACT: usize = 0;
const PART: usize = 1;
const NONE: usize = 2;
const WRONG: usize = 3;

/// The number of answers in each class for each crate and subject, and a line for each answer that is not exact.
#[derive(Default)]
struct Report {
    rows: BTreeMap<(String, &'static str), [usize; 4]>,
    gaps: String,
}

impl Report {
    fn add(&mut self, krate: &str, subject: &'static str, class: usize, text: impl FnOnce() -> String) {
        self.rows.entry((krate.to_owned(), subject)).or_default()[class] += 1;
        if class != EXACT {
            self.gaps += &format!("{subject}\t{}\t{krate}\t{}\n", CLASSES[class], text());
        }
    }

    fn write(&self, run: &Path) -> Result<(), String> {
        let rows = self.rows.iter().map(|((krate, subject), counts)| {
            let counts = counts.map(|n| n.to_string()).join("\t");
            format!("{krate}\t{subject}\t{counts}\n")
        });
        append(&run.join("rows.tsv"), &rows.collect::<String>())?;
        append(&run.join("gaps.tsv"), &self.gaps)
    }
}

/// Add text to a file. Several crates do this at one time.
fn append(to: &Path, text: &str) -> Result<(), String> {
    let file = fs::File::options().create(true).append(true).open(to);
    file.and_then(|mut file| file.write_all(text.as_bytes()))
        .map_err(|e| format!("{}: {e}", to.display()))
}

/// The expressions and the bound names of each file by their first and their last byte.
type Rows<'tcx> = BTreeMap<PathBuf, BTreeMap<(usize, usize, bool), Row<'tcx>>>;

/// What rustc gives to the copies of an expression, or of a name that a pattern binds. The expansions of a macro can give
/// one place several types, each with the generics of its own item.
struct Row<'tcx> {
    node: hir::HirId,
    span: Span,
    /// Each type before and after its adjustments.
    types: Vec<(DefId, [ty::Ty<'tcx>; 2])>,
    /// The method that a call selects. The call has no parentheses around it.
    methods: Vec<(DefId, (usize, usize), DefId, ty::GenericArgs<'tcx>)>,
}

struct Oracle;

impl Callbacks for Oracle {
    fn after_expansion(&mut self, compiler: &Compiler, _: TyCtxt<'_>) -> Compilation {
        // Cargo checks the crate again when the value of this variable changes.
        let value = env::var(RUN).ok().map(|v| Symbol::intern(&v));
        let read = &compiler.sess.env_depinfo;
        read.borrow_mut().insert((Symbol::intern(RUN), value));
        Compilation::Continue
    }

    fn after_analysis(&mut self, _: &Compiler, tcx: TyCtxt<'_>) -> Compilation {
        let run = env::var_os(RUN)
            .map(PathBuf::from)
            .ok_or("TYPE_ORACLE names no directory");
        if let Err(e) = run.map_err(String::from).and_then(|run| compare(tcx, &run)) {
            tcx.dcx().err(e);
        }
        Compilation::Continue
    }
}

fn compare(tcx: TyCtxt<'_>, run: &Path) -> Result<(), String> {
    let write = |to: &Path, bytes: Vec<u8>| fs::write(to, bytes).map_err(|e| format!("{}: {e}", to.display()));
    let mut writer = Writer::new(tcx, |tcx, span| Some(place(tcx, span)?.1.0));
    let library = run.join("library.types");
    if !library.exists() {
        writer.record();
        return write(&library, writer.export(|_| None).map_err(|e| e.to_string())?.types);
    }
    let root = tcx.sess.local_crate_source_file();
    let root = root
        .as_ref()
        .and_then(|f| f.local_path())
        .ok_or("the crate has no file")?;
    let (Some(base), Some(file)) = (root.parent(), root.file_name().and_then(|n| n.to_str())) else {
        return Err("the crate has no file name".into());
    };
    let cfg = |name: &str, value: Option<&str>| {
        let option = (Symbol::intern(name), value.map(Symbol::intern));
        Some(tcx.sess.config.contains(&option))
    };
    let crates: Vec<&str> = tcx.sess.opts.externs.iter().map(|(name, _)| name.as_str()).collect();
    let input = Input {
        edition: match tcx.sess.edition() {
            edition::Edition::Edition2015 => Edition::E2015,
            edition::Edition::Edition2018 => Edition::E2018,
            edition::Edition::Edition2021 => Edition::E2021,
            _ => Edition::E2024,
        },
        crates: &crates,
        cfg: &cfg,
    };
    let library = fs::read(&library).map_err(|e| format!("{}: {e}", library.display()))?;
    let name = tcx.crate_name(LOCAL_CRATE);
    if name.as_str() == "records" {
        return records::compare(tcx, &library)?.write(run);
    }
    let mut store = Store::read(&library).map_err(|e| e.to_string())?;
    for (name, entry) in tcx.sess.opts.externs.iter() {
        let Some(path) = entry.files().and_then(|mut files| files.next()) else {
            continue;
        };
        let record = path.canonicalized().with_extension("types");
        let root = store.load(&record.to_string_lossy(), &mut |p| fs::read(p).ok());
        let macros = path.canonicalized().extension().is_some_and(|e| e == DLL_EXTENSION);
        // A crate of procedural macros has no record.
        if let Some(root) = root.ok().or(macros.then_some(NO)) {
            store.know(&format!("crate {name}"), root);
        }
    }
    // The files of the build script have another name in rsc-analysis.
    let made = env::var_os(&OUT_DIR[1..]).unwrap_or_default();
    let mut load = |path: &str| {
        let path = match path.strip_prefix(OUT_DIR) {
            Some(rest) => PathBuf::from(made.clone()).join(rest.trim_start_matches('/')),
            None => base.join(path),
        };
        Some(&*fs::read(path).ok()?.leak())
    };
    let expanded = Expanded::read("crate", file, input, &store, &mut load, || false);
    let code = expanded.as_ref().ok().map(Expanded::facts);
    let facts = match (&expanded, &code) {
        (Ok(expanded), Some(code)) => expanded.written(code),
        _ => Crate::read(file, &input, &mut load),
    };
    let source = Source::new(code.as_ref().unwrap_or(&facts));
    if let Some(out) = &tcx.sess.io.output_dir {
        let file = out.join(format!("lib{name}{}.types", tcx.sess.opts.cg.extra_filename));
        if tcx.crate_types().contains(&CrateType::Rlib) {
            let record = record(name.as_str(), &source, store.clone()).map_err(|e| e.to_string())?;
            write(&file, record.types)?;
            write(&file.with_extension("places"), record.places)?;
        }
        append(&run.join("records"), &format!("{}\n", file.display()))?;
    }
    if env::var_os("CARGO_PRIMARY_PACKAGE").is_none() {
        return Ok(());
    }
    let types = Types::new(&facts, &source, store);

    let (mut rows, mut patterns) = (Rows::new(), Vec::new());
    // The code of a derive or an attribute macro has the places of the names and the types that it reads.
    let written = |d: DefId| {
        let kind = tcx.def_span(d).ctxt().outer_expn_data().kind;
        !tcx.is_typeck_child(d) && !matches!(kind, ExpnKind::Macro(MacroKind::Derive | MacroKind::Attr, _))
    };
    for owner in tcx.hir_body_owners().filter(|d| written(d.to_def_id())) {
        let mut body = Body {
            tcx,
            owner: owner.to_def_id(),
            types: tcx.typeck(owner),
            rows: &mut rows,
            patterns: &mut patterns,
            around: None,
        };
        body.visit_body(tcx.hir_body_owned_by(owner));
    }
    for (path, at, copy) in patterns {
        if let Some(row) = rows.get_mut(&path).and_then(|rows| rows.get_mut(&at))
            && !row.types.contains(&copy)
        {
            row.types.push(copy);
        }
    }
    let mut named = Named { tcx, rows: &mut rows };
    tcx.hir_visit_all_item_likes_in_crate(&mut named);
    let mut report = Report::default();
    for (path, rows) in &rows {
        let (dir, path) = match path.strip_prefix(&made) {
            Ok(rest) if !made.is_empty() => (Some(OUT_DIR.into()), rest),
            _ => (None, path.strip_prefix(base).unwrap_or(path)),
        };
        let parts = dir.into_iter().chain(path.iter().map(|part| part.to_string_lossy()));
        let path = parts.collect::<Vec<_>>().join("/");
        for (&(lo, hi, binding), row) in rows {
            let (store, lo, hi) = (types.store(), lo as u32, hi as u32);
            let text = || format!("{path}\t{lo}\t{hi}\t{}", what(tcx, row));
            let own = if binding {
                types.binding(&path, lo).map(|t| [t; 2])
            } else {
                types.at(&path, lo, hi)
            };
            let own = own.filter(|[t, _]| *t != NO && store.t.kind(*t) != K::Error);
            // Only copies with one type or one method have an answer.
            let first = row.types.first().map(|(owner, [t, _])| writer.ty(*t, *owner));
            let several = row
                .types
                .iter()
                .any(|(owner, [t, _])| Some(writer.ty(*t, *owner)) != first);
            let mut class = if own.is_some() || several { EXACT } else { NONE };
            let copies = row.types.iter().flat_map(|(owner, types)| types.map(|t| (*owner, t)));
            for (i, (own, (owner, t))) in own.into_iter().flatten().cycle().zip(copies).enumerate() {
                let rustc = writer.ty(t, owner);
                let new = verdict((&store, own), (&writer.store, rustc));
                let after = if i % 2 == 0 { "" } else { " after its adjustment" };
                if new == WRONG && class < WRONG {
                    let own = store.show(own, &|d| store.path_of(d));
                    let text = format!("rsc-analysis gives `{own}`{after}, and rustc `{t}`");
                    tcx.dcx().span_warn(row.span, text);
                }
                class = class.max(if new == WRONG || after.is_empty() { new } else { EXACT });
            }
            report.add(name.as_str(), if binding { "names" } else { "types" }, class, text);
            let mut class = EXACT;
            let copies = row.methods.iter().map(|&(owner, _, method, given)| {
                let args = writer.args(given.iter(), owner);
                (writer.def(method), writer.store.t.make(K::Tuple, &[], &args))
            });
            let copies: Vec<(D, T)> = copies.collect();
            let several = |part: fn(&(D, T)) -> u32| copies.iter().any(|copy| part(copy) != part(&copies[0]));
            let several = [several(|copy| copy.0), several(|copy| copy.1)];
            for (&(_, (lo, hi), method, given), &(rustc, args)) in row.methods.iter().zip(&copies) {
                let Some((d, own)) = types.selection(&path, lo as u32, hi as u32) else {
                    class = class.max(if several[0] { EXACT } else { NONE });
                    continue;
                };
                let same = store.path_of(d) == writer.store.path_of(rustc);
                let new = match verdict((&store, own), (&writer.store, args)) {
                    _ if !same => WRONG,
                    PART if several[1] => EXACT,
                    new => new,
                };
                if new == WRONG && class < WRONG {
                    let own = store.path_of(d) + " with " + &store.show(own, &|d| store.path_of(d));
                    let theirs = tcx.def_path_str_with_args(method, given);
                    tcx.dcx()
                        .span_warn(row.span, format!("rsc-analysis selects `{own}`, and rustc `{theirs}`"));
                }
                class = class.max(new);
            }
            if !row.methods.is_empty() {
                report.add(name.as_str(), "methods", class, text);
            }
        }
    }
    report.write(run)
}

/// What stands at a place, for the search of the cause of a gap.
fn what(tcx: TyCtxt<'_>, row: &Row<'_>) -> String {
    let (hir::Node::Expr(e), Some((owner, _))) = (tcx.hir_node(row.node), row.types.first()) else {
        return "binding".into();
    };
    let types = tcx.typeck(owner.expect_local());
    let named = |d| tcx.def_path_str(d);
    match e.kind {
        hir::ExprKind::MethodCall(..) => format!(
            "method {}",
            types.type_dependent_def_id(e.hir_id).map_or_else(String::new, named)
        ),
        hir::ExprKind::Path(ref path) => match types.qpath_res(path, e.hir_id) {
            Res::Local(id) => format!("local {}", place(tcx, tcx.hir_span(id)).map_or(0, |(_, (lo, _))| lo)),
            Res::Def(kind, d) => format!("{} {}", kind.descr(d), named(d)),
            other => format!("{other:?}"),
        },
        hir::ExprKind::Field(_, name) => format!("field {name}"),
        hir::ExprKind::Call(..) => "call".into(),
        hir::ExprKind::Closure(_) => "closure".into(),
        hir::ExprKind::Lit(_) => "literal".into(),
        _ => "other".into(),
    }
}

/// The file, the first and the last byte of code that the source writes. Code from a macro has none.
fn place(tcx: TyCtxt<'_>, span: Span) -> Option<(PathBuf, (usize, usize))> {
    if !span.ctxt().is_root() || span.is_dummy() {
        return None;
    }
    let file = tcx.sess.source_map().lookup_source_file(span.lo());
    let FileName::Real(name) = &file.name else { return None };
    let at = |p| file.original_relative_byte_pos(p).0 as usize;
    Some((name.local_path()?.to_owned(), (at(span.lo()), at(span.hi()))))
}

/// The class of an answer against the term of rustc.
fn verdict((own, a): (&Store, T), (rustc, b): (&Store, T)) -> usize {
    if own.t.kind(a) == K::Error {
        return PART;
    }
    let head = |s: &Store, t: T| s.head(t, &|d| s.path_of(d));
    // The clauses of a `dyn` type have the order of their definitions, which differs between the stores.
    let parts = |s: &Store, t: T| {
        let mut parts = s.t.args(t).to_vec();
        if s.t.kind(t) == K::Dyn {
            parts.sort_by_key(|p| head(s, *p));
        }
        parts
    };
    let (x, y) = (parts(own, a), parts(rustc, b));
    if own.t.kind(a) != rustc.t.kind(b) || x.len() != y.len() || head(own, a) != head(rustc, b) {
        return WRONG;
    }
    let pairs = x.into_iter().zip(y);
    pairs.map(|(a, b)| verdict((own, a), (rustc, b))).max().unwrap_or(EXACT)
}

/// Drops each expression at the place of a type. A macro can write one there, for example the constructor of a struct.
struct Named<'a, 'tcx> {
    tcx: TyCtxt<'tcx>,
    rows: &'a mut Rows<'tcx>,
}

impl<'tcx> Visitor<'tcx> for Named<'_, 'tcx> {
    type NestedFilter = OnlyBodies;

    fn maybe_tcx(&mut self) -> TyCtxt<'tcx> {
        self.tcx
    }

    fn visit_ty(&mut self, ty: &'tcx hir::Ty<'tcx, hir::AmbigArg>) {
        if let Some((path, (lo, hi))) = place(self.tcx, ty.span)
            && let Some(rows) = self.rows.get_mut(&path)
        {
            rows.remove(&(lo, hi, false));
        }
        intravisit::walk_ty(self, ty);
    }
}

/// Collects the types and the methods of one body.
struct Body<'a, 'tcx> {
    tcx: TyCtxt<'tcx>,
    owner: DefId,
    types: &'tcx ty::TypeckResults<'tcx>,
    rows: &'a mut Rows<'tcx>,
    /// The place and the type of each literal pattern. A macro can write an expression there too.
    patterns: &'a mut Vec<(PathBuf, (usize, usize, bool), (DefId, [ty::Ty<'tcx>; 2]))>,
    /// The place of the expression around the current one.
    around: Option<(PathBuf, (usize, usize))>,
}

impl<'tcx> Body<'_, 'tcx> {
    fn add(
        &mut self,
        path: PathBuf,
        at: (usize, usize, bool),
        (node, span): (hir::HirId, Span),
        types: [ty::Ty<'tcx>; 2],
    ) -> &mut Row<'tcx> {
        let row = self.rows.entry(path).or_default().entry(at).or_insert(Row {
            node,
            span,
            types: Vec::new(),
            methods: Vec::new(),
        });
        if !row.types.contains(&(self.owner, types)) {
            row.types.push((self.owner, types));
        }
        row
    }
}

impl<'tcx> Visitor<'tcx> for Body<'_, 'tcx> {
    fn visit_nested_body(&mut self, id: hir::BodyId) {
        self.visit_body(self.tcx.hir_body(id));
    }

    // A constant such as the length of an array is a body of its own.
    fn visit_anon_const(&mut self, _: &'tcx hir::AnonConst) {}

    fn visit_pat(&mut self, p: &'tcx hir::Pat<'tcx>) {
        // `(a, b) = c` binds a name `lhs` at the places of `a` and `b`.
        let text = |span| self.tcx.sess.source_map().span_to_snippet(span).unwrap_or_default();
        if let hir::PatKind::Binding(_, _, name, _) = p.kind
            && text(name.span).trim_start_matches("r#") == name.as_str()
            && let Some((path, (lo, hi))) = place(self.tcx, name.span)
            && let Some(ty) = self.types.node_type_opt(p.hir_id)
        {
            self.add(path, (lo, hi, true), (p.hir_id, name.span), [ty; 2]);
        }
        intravisit::walk_pat(self, p);
    }

    fn visit_pat_expr(&mut self, e: &'tcx hir::PatExpr<'tcx>) {
        if let Some((path, (lo, hi))) = place(self.tcx, e.span)
            && let Some(ty) = self.types.node_type_opt(e.hir_id)
        {
            self.patterns.push((path, (lo, hi, false), (self.owner, [ty; 2])));
        }
        intravisit::walk_pat_expr(self, e);
    }

    fn visit_expr(&mut self, e: &'tcx hir::Expr<'tcx>) {
        // `(a, b) = c` gives an assignment of a new name to `a` at the place of `a`.
        if let hir::ExprKind::Assign(to, ..) = e.kind
            && to.span == e.span
        {
            return self.visit_expr(to);
        }
        let text = || self.tcx.sess.source_map().span_to_snippet(e.span).unwrap_or_default();
        let made = match e.kind {
            // rustc adds a closure at the body of an `async` function, and its own names.
            hir::ExprKind::Closure(c) => matches!(c.kind, hir::ClosureKind::Coroutine(_)),
            hir::ExprKind::DropTemps(_) => true,
            // The value of `line!()` in a macro has the place of the call of that macro.
            hir::ExprKind::Lit(_) => text().ends_with([')', ']', '}']),
            // `#[async_trait]` replaces the body of a function by a call that has the place of the word `async`.
            hir::ExprKind::Block(block, _) => {
                let tail = block.expr.map(|tail| tail.span.source_callsite());
                tail.is_some_and(|tail| !e.span.contains(tail))
            }
            hir::ExprKind::Call(..) => !text().ends_with(')'),
            // The `val` of a `?` has the place of the `?`, and `(a?)` gives the parentheses to the `match` around it.
            hir::ExprKind::Path(hir::QPath::Resolved(_, path)) => path.segments[0].ident.span.is_dummy(),
            _ => false,
        };
        // `$name::new` can start at the `$` in the rules of the macro.
        let start = e.span.with_hi(e.span.lo() + BytePos(1));
        let start = self.tcx.sess.source_map().span_to_snippet(start);
        let place = place(self.tcx, e.span).filter(|_| !made && start.as_deref() != Ok("$"));
        // An operator such as `?` gives several expressions at one place. The outer one is the one in the source.
        if place.is_some()
            && place != self.around
            && let Some((path, range)) = place.clone()
            && let Some(ty) = self.types.node_type_opt(e.hir_id)
        {
            let after = self.types.expr_ty_adjusted_opt(e).unwrap_or(ty);
            let method = self.types.type_dependent_def_id(e.hir_id).and_then(|d| {
                let hir::ExprKind::MethodCall(_, receiver, _, end) = e.kind else {
                    return None;
                };
                let start = if end.hi() == e.span.hi() {
                    e.span
                } else {
                    receiver.span.source_callsite()
                };
                let (_, call) = self::place(self.tcx, e.span.with_lo(start.lo()).with_hi(end.hi()))?;
                Some((self.owner, call, d, self.types.node_args(e.hir_id)))
            });
            let row = self.add(path, (range.0, range.1, false), (e.hir_id, e.span), [ty, after]);
            row.methods
                .extend(method.filter(|method| !row.methods.contains(method)));
        }
        let around = place.or_else(|| self.around.clone());
        let around = std::mem::replace(&mut self.around, around);
        intravisit::walk_expr(self, e);
        self.around = around;
    }
}

fn main() {
    // Cargo gives the path of rustc first. The lints of a crate do not matter here.
    let args = env::args().take(1).chain(env::args().skip(2));
    let args: Vec<String> = args.chain(["--cap-lints".into(), "warn".into()]).collect();
    rustc_driver::compiler_entrypoint(&args, &mut Oracle)
}
