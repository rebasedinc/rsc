//! Compares each type that rsc-analysis states with the type that the pinned rustc gives.
//! `cargo xtask compare-types` starts this program in place of rustc for `library.rs`, then for the crates of a workspace
//! and each crate that they use. `TYPE_ORACLE` names a directory for the results of this run.
//!
//! The first crate gives `library.types`, the record of the standard library. Each other library writes its record
//! beside its metadata. rsc-analysis makes it from the source, as it does for a user.
//!
//! Each wrong type is a warning at its expression. `rows.tsv` gets one row for each crate of the workspace: its name, then
//! the number of expressions with an exact type, a type with an unknown part, no type and a wrong type.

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

use std::{
    collections::BTreeMap,
    env, fs,
    io::Write as _,
    path::{Path, PathBuf},
};

use record::Writer;
use rsc_analysis::{
    store::{self, K, NO, Store, T},
    typed::{Source, Types, record},
};
use rsc_resolve::{Crate, Input, expand::Expanded};
use rsc_syntax::Edition;
use rustc_driver::{Callbacks, Compilation};
use rustc_hir::{
    self as hir,
    def_id::{DefId, LOCAL_CRATE},
    intravisit::{self, Visitor},
};
use rustc_interface::interface::Compiler;
use rustc_middle::ty::{self, TyCtxt};
use rustc_span::{FileName, Span, Symbol, edition};
use rustc_structures::CrateType;

const RUN: &str = "TYPE_ORACLE";

/// The expressions of each file by their first and their last byte, with the types that rustc gives to their copies, each
/// before and after its adjustments.
type Rows<'tcx> = BTreeMap<PathBuf, BTreeMap<(usize, usize), Row<'tcx>>>;

struct Row<'tcx> {
    span: Span,
    /// The expansions of a macro can give one place several types, each with the generics of its own item.
    types: Vec<(DefId, [ty::Ty<'tcx>; 2])>,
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
        return write(&library, writer.store.export(0).map_err(|e| e.to_string())?);
    }
    let root = tcx.sess.local_crate_source_file();
    let root = root
        .as_ref()
        .and_then(|f| f.local_path())
        .ok_or("the crate has no file")?;
    let (Some(base), Some(name)) = (root.parent(), root.file_name().and_then(|n| n.to_str())) else {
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
    let mut store = Store::read(&library).map_err(|e| e.to_string())?;
    for (name, entry) in tcx.sess.opts.externs.iter() {
        let path = entry.files().and_then(|mut files| files.next());
        let path = path.map(|p| p.canonicalized().with_extension("types"));
        // A crate of procedural macros has no record.
        let root = path.map(|p| store.load(&p.to_string_lossy(), &mut |p| fs::read(p).ok()));
        if let Some(Ok(root)) = root {
            store.know(&format!("crate {name}"), root);
        }
    }
    let mut load = |path: &str| Some(&*fs::read(base.join(path)).ok()?.leak());
    let expanded = Expanded::read("crate", name, input, &|path| store.macro_at(path), &mut load, || false);
    let code = expanded.as_ref().ok().map(Expanded::facts);
    let facts = match (&expanded, &code) {
        (Ok(expanded), Some(code)) => expanded.written(code),
        _ => Crate::read(name, &input, &mut load),
    };
    let source = Source::new(code.as_ref().unwrap_or(&facts));
    let name = tcx.crate_name(LOCAL_CRATE);
    if tcx.crate_types().contains(&CrateType::Rlib)
        && let Some(out) = &tcx.sess.io.output_dir
    {
        let bytes = record(name.as_str(), &source, store.clone()).map_err(|e| e.to_string())?;
        let file = format!("lib{name}{}.types", tcx.sess.opts.cg.extra_filename);
        write(&out.join(file), bytes)?;
    }
    if env::var_os("CARGO_PRIMARY_PACKAGE").is_none() {
        return Ok(());
    }
    let types = Types::new(&facts, &source, store);

    let mut rows = Rows::new();
    // A derive gives its code the places of the fields.
    let written =
        |d: DefId| !tcx.is_typeck_child(d) && !tcx.opt_parent(d).is_some_and(|up| tcx.is_automatically_derived(up));
    for owner in tcx.hir_body_owners().filter(|d| written(d.to_def_id())) {
        let mut body = Body {
            tcx,
            owner: owner.to_def_id(),
            types: tcx.typeck(owner),
            rows: &mut rows,
            around: None,
        };
        body.visit_body(tcx.hir_body_owned_by(owner));
    }
    let mut counts = [0; 4];
    for (path, rows) in &rows {
        let path = path.strip_prefix(base).unwrap_or(path);
        let path = path
            .iter()
            .map(|part| part.to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        for (&(lo, hi), row) in rows {
            let own = types.at(&path, lo as u32, hi as u32).filter(|[t, _]| *t != NO);
            let Some(own) = own else {
                counts[2] += 1;
                continue;
            };
            let store = types.store();
            let mut class = 0;
            let types = (row.types.iter()).flat_map(|&(owner, types)| types.map(|t| (owner, t)));
            for (i, (own, (owner, t))) in own.into_iter().cycle().zip(types).enumerate() {
                let rustc = writer.ty(t, owner);
                match verdict((&store, own), (&writer.store, rustc)) {
                    Some(exact) if i % 2 == 0 => class = class.max(usize::from(!exact)),
                    None if class < 3 => {
                        let own = store.show(own, &|d| store.path_of(d));
                        let after = if i % 2 == 0 { "" } else { " after its adjustment" };
                        let text = format!("rsc-analysis gives `{own}`{after}, and rustc `{t}`");
                        tcx.dcx().span_warn(row.span, text);
                        class = 3;
                    }
                    _ => {}
                }
            }
            counts[if store.t.kind(own[0]) == K::Error { 2 } else { class }] += 1;
        }
    }
    let mut out = fs::File::options()
        .create(true)
        .append(true)
        .open(run.join("rows.tsv"))
        .map_err(|e| e.to_string())?;
    let counts = counts.map(|n: usize| n.to_string()).join("\t");
    out.write_all(format!("{name}\t{counts}\n").as_bytes())
        .map_err(|e| e.to_string())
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

/// Whether an answer is the type of rustc in full. An answer with an unknown part gives false, a wrong one none.
fn verdict((own, a): (&Store, T), (rustc, b): (&Store, T)) -> Option<bool> {
    if own.t.kind(a) == K::Error {
        return Some(false);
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
    let same = own.t.kind(a) == rustc.t.kind(b) && x.len() == y.len() && head(own, a) == head(rustc, b);
    let mut pairs = x.into_iter().zip(y);
    pairs.try_fold(same.then_some(true)?, |exact, (a, b)| {
        Some(verdict((own, a), (rustc, b))? && exact)
    })
}

/// Collects the type of each expression of one body.
struct Body<'a, 'tcx> {
    tcx: TyCtxt<'tcx>,
    owner: DefId,
    types: &'tcx ty::TypeckResults<'tcx>,
    rows: &'a mut Rows<'tcx>,
    /// The place of the expression around the current one.
    around: Option<(PathBuf, (usize, usize))>,
}

impl<'tcx> Visitor<'tcx> for Body<'_, 'tcx> {
    fn visit_nested_body(&mut self, id: hir::BodyId) {
        self.visit_body(self.tcx.hir_body(id));
    }

    // A constant such as the length of an array is a body of its own.
    fn visit_anon_const(&mut self, _: &'tcx hir::AnonConst) {}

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
            _ => false,
        };
        let place = place(self.tcx, e.span).filter(|_| !made);
        // An operator such as `?` gives several expressions at one place. The outer one is the one in the source.
        if place.is_some()
            && place != self.around
            && let Some((path, range)) = place.clone()
            && let Some(ty) = self.types.node_type_opt(e.hir_id)
        {
            let row = self.rows.entry(path).or_default().entry(range).or_insert(Row {
                span: e.span,
                types: Vec::new(),
            });
            let types = (self.owner, [ty, self.types.expr_ty_adjusted_opt(e).unwrap_or(ty)]);
            if !row.types.contains(&types) {
                row.types.push(types);
            }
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
