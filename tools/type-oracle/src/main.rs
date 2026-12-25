//! Compares each type that rsc-analysis states with the type that the pinned rustc gives.
//! `cargo xtask compare-types` starts this program in place of rustc for the crates of a workspace.
//!
//! Each wrong type is a warning at its expression. The file that `TYPE_ORACLE` names gets one row for each crate: its
//! name, then the number of expressions with an exact type, a type with an unknown part, no type and a wrong type.

#![feature(rustc_private)]

extern crate rustc_driver;
extern crate rustc_hir;
extern crate rustc_interface;
extern crate rustc_middle;
extern crate rustc_span;

use std::{
    collections::{BTreeMap, HashMap},
    env, fs,
    io::Write as _,
    path::{Path, PathBuf},
};

use rsc_analysis::{Ty, Typed, Types};
use rsc_resolve::{Crate, Input};
use rsc_syntax::{Edition, NodeKind};
use rustc_driver::{Callbacks, Compilation};
use rustc_hir::{
    self as hir,
    def_id::{DefId, LOCAL_CRATE},
    intravisit::{self, Visitor},
};
use rustc_interface::interface::Compiler;
use rustc_middle::ty::{self, TyCtxt};
use rustc_span::{FileName, Span, Symbol, edition};

const ROWS: &str = "TYPE_ORACLE";

/// The index of a file and the first and the last byte of an expression.
type Place = (usize, usize, usize);

/// What rustc and rsc-analysis state for one expression.
struct Row<'tcx> {
    span: Span,
    rustc: ty::Ty<'tcx>,
    own: Option<Ty>,
}

struct Oracle;

impl Callbacks for Oracle {
    fn after_expansion(&mut self, compiler: &Compiler, _: TyCtxt<'_>) -> Compilation {
        // Cargo checks the crate again when the value of this variable changes.
        let value = env::var(ROWS).ok().map(|v| Symbol::intern(&v));
        let read = &compiler.sess.env_depinfo;
        read.borrow_mut().insert((Symbol::intern(ROWS), value));
        Compilation::Continue
    }

    fn after_analysis(&mut self, _: &Compiler, tcx: TyCtxt<'_>) -> Compilation {
        if let Err(e) = compare(tcx) {
            tcx.dcx().err(e);
        }
        Compilation::Continue
    }
}

fn compare(tcx: TyCtxt<'_>) -> Result<(), String> {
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
    let facts = Crate::read(name, &input, &mut |path| Some(fs::read(base.join(path)).ok()?.leak()));
    // The first tree of a file stands for each branch of a macro call that has a tree of its own.
    let mut files = HashMap::new();
    for (i, (path, _)) in facts.files().enumerate() {
        files.entry(base.join(path)).or_insert(i);
    }

    let mut rows = BTreeMap::new();
    for owner in tcx.hir_body_owners().filter(|d| !tcx.is_typeck_child(d.to_def_id())) {
        let mut body = Body {
            tcx,
            types: tcx.typeck(owner),
            files: &files,
            rows: &mut rows,
        };
        body.visit_body(tcx.hir_body_owned_by(owner));
    }
    let types = Types::new(&facts);
    for (file, (path, tree)) in facts.files().enumerate() {
        let first = files[&base.join(path)];
        for item in tree.root().descendants().filter(|n| n.kind() == NodeKind::Item) {
            let Some(typed) = Typed::of(&types, file, &item.range()) else {
                continue;
            };
            for node in item.descendants() {
                if let Some(row) = rows.get_mut(&(first, node.range().start, node.range().end)) {
                    row.own = row.own.take().or_else(|| typed.ty(node));
                }
            }
        }
    }

    let judge = Judge {
        tcx,
        types: &types,
        files: &files,
    };
    let mut counts = [0; 4];
    for row in rows.values() {
        let class = match row.own.as_ref().map(|own| judge.verdict(own, row.rustc)) {
            Some(Some(true)) => 0,
            Some(Some(false)) => 1,
            None => 2,
            Some(None) => {
                let text = format!("rsc-analysis gives `{:?}`, and rustc `{}`", row.own, row.rustc);
                tcx.dcx().span_warn(row.span, text);
                3
            }
        };
        counts[class] += 1;
    }
    let out = env::var_os(ROWS).ok_or("TYPE_ORACLE names no file")?;
    let mut out = fs::File::options()
        .create(true)
        .append(true)
        .open(out)
        .map_err(|e| e.to_string())?;
    let counts = counts.map(|n: usize| n.to_string()).join("\t");
    out.write_all(format!("{}\t{counts}\n", tcx.crate_name(LOCAL_CRATE)).as_bytes())
        .map_err(|e| e.to_string())
}

/// The place of code that the source writes. Code from a macro has none.
fn place(tcx: TyCtxt<'_>, files: &HashMap<PathBuf, usize>, span: Span) -> Option<Place> {
    if !span.ctxt().is_root() || span.is_dummy() {
        return None;
    }
    let file = tcx.sess.source_map().lookup_source_file(span.lo());
    let FileName::Real(name) = &file.name else { return None };
    let at = |p| file.original_relative_byte_pos(p).0 as usize;
    Some((*files.get::<Path>(name.local_path()?)?, at(span.lo()), at(span.hi())))
}

/// Collects the type of each expression of one body.
struct Body<'a, 'tcx> {
    tcx: TyCtxt<'tcx>,
    types: &'tcx ty::TypeckResults<'tcx>,
    files: &'a HashMap<PathBuf, usize>,
    rows: &'a mut BTreeMap<Place, Row<'tcx>>,
}

impl<'tcx> Visitor<'tcx> for Body<'_, 'tcx> {
    fn visit_nested_body(&mut self, id: hir::BodyId) {
        self.visit_body(self.tcx.hir_body(id));
    }

    // A constant such as the length of an array is a body of its own.
    fn visit_anon_const(&mut self, _: &'tcx hir::AnonConst) {}

    fn visit_expr(&mut self, e: &'tcx hir::Expr<'tcx>) {
        let made = match e.kind {
            // rustc adds a closure at the body of an `async` function.
            hir::ExprKind::Closure(c) => matches!(c.kind, hir::ClosureKind::Coroutine(_)),
            // The value of `line!()` in a macro has the place of the call of that macro.
            hir::ExprKind::Lit(_) => {
                let text = self.tcx.sess.source_map().span_to_snippet(e.span);
                text.is_ok_and(|t| t.ends_with([')', ']', '}']))
            }
            _ => false,
        };
        if let Some(place) = place(self.tcx, self.files, e.span).filter(|_| !made)
            && let Some(rustc) = self.types.node_type_opt(e.hir_id)
        {
            let row = Row {
                span: e.span,
                rustc,
                own: None,
            };
            self.rows.entry(place).or_insert(row);
        }
        intravisit::walk_expr(self, e);
    }
}

struct Judge<'a, 'tcx> {
    tcx: TyCtxt<'tcx>,
    types: &'a Types<'a>,
    files: &'a HashMap<PathBuf, usize>,
}

impl<'tcx> Judge<'_, 'tcx> {
    /// Whether an answer is the type of rustc in full. An answer with an unknown part gives false, a wrong one none.
    fn verdict(&self, own: &Ty, rustc: ty::Ty<'tcx>) -> Option<bool> {
        let all = |own: &[Ty], rustc: &[ty::Ty<'tcx>]| {
            let mut parts = own.iter().zip(rustc);
            parts.try_fold(own.len() <= rustc.len(), |exact, (a, b)| {
                Some(self.verdict(a, *b)? && exact)
            })
        };
        match (own, rustc.kind()) {
            // `Iterator` stands for each iterator of the standard library.
            (Ty::Unknown | Ty::Std("Iterator", _), _) => Some(false),
            (Ty::Ref(mutable, a), ty::Ref(_, b, m)) if *mutable == m.is_mut() => self.verdict(a, *b),
            (Ty::Std("*mut", a), ty::RawPtr(b, m)) if m.is_mut() => all(a, &[*b]),
            (Ty::Std("*const", a), ty::RawPtr(b, m)) if m.is_not() => all(a, &[*b]),
            (Ty::Slice(a), ty::Slice(b)) => self.verdict(a, *b),
            (Ty::Array(a, length), ty::Array(b, n)) => {
                let exact = self.verdict(a, *b)?;
                match (length, n.try_to_target_usize(self.tcx)) {
                    (Some(a), Some(b)) => (*a == u128::from(b)).then_some(exact),
                    _ => Some(false),
                }
            }
            (Ty::Tuple(a), ty::Tuple(b)) if a.len() == b.len() => all(a, b),
            (Ty::Param(name), ty::Param(p)) => (name == p.name.as_str()).then_some(true),
            (Ty::Std(_, a) | Ty::Local(_, _, a), ty::Adt(adt, args)) if self.names(own, adt.did()) => {
                // An answer leaves out an argument that has its default.
                let stated = self
                    .tcx
                    .generics_of(adt.did())
                    .own_args_no_defaults(self.tcx, args.as_slice());
                let stated = stated.iter().filter(|a| a.as_type().is_some()).count();
                let args: Vec<_> = args.types().collect();
                Some(all(a, &args)? && a.len() >= stated)
            }
            (Ty::Std(name, _), _) if rustc.is_primitive_ty() || rustc.is_str() => {
                (rustc.to_string() == *name).then_some(true)
            }
            _ => None,
        }
    }

    /// Whether an answer names this struct, enum or union.
    fn names(&self, own: &Ty, id: DefId) -> bool {
        if let Some((file, item)) = self.types.declaration(own) {
            let name = self.tcx.def_ident_span(id).and_then(|s| place(self.tcx, self.files, s));
            return name.is_some_and(|(f, start, _)| f == file && item.range().contains(&start));
        }
        let below = |path: &str| path.split_once("::").map(|(_, path)| path.to_owned());
        !id.is_local()
            && own
                .path()
                .is_some_and(|p| below(&p) == below(&self.tcx.def_path_str(id)))
    }
}

fn main() {
    // Cargo gives the path of rustc first.
    let args: Vec<String> = env::args().take(1).chain(env::args().skip(2)).collect();
    rustc_driver::compiler_entrypoint(&args, &mut Oracle)
}
