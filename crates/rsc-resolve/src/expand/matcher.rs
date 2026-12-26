//! Match one arm at a time. Only one unopposed fragment transition may enter the Rust parser.

mod metavar;

use super::{Budget, Caller, Capture, Error, Piece, word};
use rsc_syntax::stream::{Fragment, Invisible, TokenBuffer};
use rsc_syntax::{Edition, Kind};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

const DEPTH: usize = 32;
const THREADS: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Spec {
    Ident,
    Lifetime,
    Tree,
    Opaque(Fragment),
}

impl Spec {
    fn read(name: &str) -> Result<Self, Error> {
        Ok(match name {
            "ident" => Self::Ident,
            "lifetime" => Self::Lifetime,
            "tt" => Self::Tree,
            "expr" => Self::Opaque(Fragment::Expr),
            "expr_2021" => Self::Opaque(Fragment::Expr2021),
            "pat" => Self::Opaque(Fragment::Pat),
            "pat_param" => Self::Opaque(Fragment::PatParam),
            "ty" => Self::Opaque(Fragment::Ty),
            "path" => Self::Opaque(Fragment::Path),
            "meta" => Self::Opaque(Fragment::Meta),
            "vis" => Self::Opaque(Fragment::Vis),
            "block" => Self::Opaque(Fragment::Block),
            "item" => Self::Opaque(Fragment::Item),
            "stmt" => Self::Opaque(Fragment::Stmt),
            "literal" => Self::Opaque(Fragment::Literal),
            "guard" => return Err(Error::Feature("macro_guard_matcher")),
            _ => return Err(Error::Unsupported(name.to_owned())),
        })
    }

    fn starts(self, input: &[Piece], edition: Edition) -> bool {
        use Fragment as F;
        let Some(p) = input.first() else { return false };
        if let Some((Invisible::MetaVar(kind), true)) = p.invisible {
            return match self {
                Self::Tree => true,
                Self::Opaque(f) => {
                    f == kind
                        || matches!(
                            (f, kind),
                            (
                                F::Expr | F::Expr2021,
                                F::Expr | F::Expr2021 | F::Block | F::Literal | F::Path
                            ) | (F::Pat | F::PatParam, F::Pat | F::PatParam | F::Literal | F::Path)
                                | (F::Ty, F::Path)
                        )
                }
                _ => false,
            };
        }
        let name = matches!(p.kind, Kind::Ident | Kind::RawIdent | Kind::Keyword);
        let literal = matches!(p.kind, Kind::Literal(_)) || matches!(p.text(), "true" | "false" | "-");
        match self {
            Self::Tree => !p.close(),
            Self::Ident => name && p.text() != "_",
            Self::Lifetime => matches!(p.kind, Kind::Lifetime | Kind::RawLifetime),
            Self::Opaque(F::Literal) => literal,
            Self::Opaque(F::Meta) => name || p.text() == ":",
            Self::Opaque(F::Block) => p.text() == "{",
            // Decide competition with a literal or another capture before committing to the type grammar.
            Self::Opaque(F::Ty) => match p.kind {
                Kind::Ident | Kind::RawIdent | Kind::Lifetime | Kind::RawLifetime => true,
                Kind::Keyword | Kind::ForcedKeyword => {
                    let text = p.text();
                    matches!(
                        text.strip_prefix("k#").unwrap_or(text),
                        "crate"
                            | "self"
                            | "Self"
                            | "super"
                            | "extern"
                            | "fn"
                            | "for"
                            | "impl"
                            | "unsafe"
                            | "typeof"
                            | "dyn"
                    )
                }
                Kind::Punct(_) => match compound(input) {
                    1 => matches!(p.text(), "(" | "[" | "?" | "!" | "<" | "&" | "*" | "_"),
                    2 => matches!((p.text(), word(input, 1)), (":", ":") | ("&", "&") | ("<", "<")),
                    _ => false,
                },
                _ => false,
            },
            Self::Opaque(F::Expr | F::Expr2021) => {
                let modern = self == Self::Opaque(F::Expr) && edition >= Edition::E2024;
                match p.text() {
                    "_" | "const" => modern,
                    "let" | "fn" | "pub" | "struct" | "mod" | "enum" | "type" => false,
                    _ => name || literal || p.open() || matches!(p.text(), "&" | "*" | "!" | "|" | "<" | "." | ":"),
                }
            }
            Self::Opaque(_) => !p.close() && !matches!(p.text(), "," | ";" | "="),
        }
    }

    fn follow(self, next: &[Piece], edition: Edition) -> bool {
        use Fragment as F;
        let Some(first) = next.first().filter(|p| !p.close()) else {
            return true;
        };
        let text = first.text();
        let arrow = text == "=" && word(next, 1) == ">" && compound(next) == 2;
        match self {
            Self::Opaque(F::Expr | F::Expr2021 | F::Stmt) => arrow || matches!(text, "," | ";"),
            Self::Opaque(F::Pat | F::PatParam) => {
                matches!(text, "," | "=" | "if" | "in")
                    || text == "|" && (self == Self::Opaque(F::PatParam) || edition < Edition::E2021)
            }
            Self::Opaque(F::Ty | F::Path) => {
                matches!(text, "," | "=" | "|" | ";" | ":" | ">" | "[" | "{" | "as" | "where")
                    || text == "$" && word(next, 3) == "block"
            }
            _ => true,
        }
    }
}

fn group_end(tokens: &[Piece], at: usize) -> Result<usize, Error> {
    let mut depth = 0usize;
    for (i, p) in tokens.iter().enumerate().skip(at) {
        if p.open() {
            depth += 1;
        } else if p.close() {
            depth = depth.checked_sub(1).ok_or(Error::Definition)?;
            if depth == 0 {
                return Ok(i);
            }
        }
    }
    Err(Error::Definition)
}

struct Repeat {
    body: Range<usize>,
    separator: Option<usize>,
    op: usize,
}

fn repeat(tokens: &[Piece], at: usize) -> Result<Repeat, Error> {
    let end = group_end(tokens, at + 1)?;
    let op = |i| matches!(word(tokens, i), "*" | "+" | "?");
    let separator = (!op(end + 1)).then_some(end + 1);
    let index = end + 1 + separator.map_or(0, |start| compound(&tokens[start..]));
    if !op(index) || separator.is_some() && word(tokens, index) == "?" {
        return Err(Error::Definition);
    }
    Ok(Repeat {
        body: at + 2..end,
        separator,
        op: index,
    })
}

// Literal tokens and variable names refer to the original definition.
enum Step {
    Token(Range<usize>),
    Bind(usize, Spec),
    Enter(Option<usize>),
    Exit(usize, Option<usize>),
    Again(usize),
}

#[derive(Default)]
struct Program {
    code: Vec<Step>,
    variables: BTreeMap<Arc<str>, (Spec, Vec<usize>)>,
    expressions: BTreeMap<usize, metavar::Expression>,
}

impl Program {
    fn compile(
        &mut self,
        tokens: &[Piece],
        offset: usize,
        path: &mut Vec<usize>,
        edition: Edition,
        preceding: &mut Vec<Spec>,
    ) -> Result<bool, Error> {
        let mut empty = true;
        if path.len() > DEPTH {
            return Err(Error::Limit);
        }
        let mut i = 0;
        while i < tokens.len() {
            // Each nullable group has two paths to check. At most one entry
            // per fragment kind can reach the next literal or capture.
            if !(word(tokens, i) == "$" && word(tokens, i + 1) == "(") {
                if preceding.iter().any(|spec| !spec.follow(&tokens[i..], edition)) {
                    return Err(Error::Definition);
                }
                preceding.clear();
            }
            if word(tokens, i) != "$" {
                empty = false;
                let next = i + compound(&tokens[i..]);
                self.code.push(Step::Token(offset + i..offset + next));
                i = next;
            } else if word(tokens, i + 1) == "(" {
                let r = repeat(tokens, i)?;
                let op = word(tokens, r.op);
                let enter = self.code.len();
                self.code.push(Step::Enter(None));
                path.push(enter);
                let mut ends = preceding.clone();
                let nullable =
                    self.compile(&tokens[r.body.clone()], offset + r.body.start, path, edition, &mut ends)?;
                path.pop();
                if nullable && r.separator.is_none() {
                    return Err(Error::Definition);
                }
                if let Some(start) = r.separator
                    && ends.iter().any(|spec| !spec.follow(&tokens[start..r.op], edition))
                {
                    return Err(Error::Definition);
                }
                if op == "+" && !nullable {
                    preceding.clear();
                    empty = false;
                }
                for spec in ends {
                    if !preceding.contains(&spec) {
                        preceding.push(spec);
                    }
                }
                let again = self.code.len() + 1;
                self.code.push(Step::Exit(enter, (op != "?").then_some(again)));
                if let Some(separator) = r.separator {
                    self.code.push(Step::Token(offset + separator..offset + r.op));
                }
                self.code.push(Step::Again(enter + 1));
                if op != "+" {
                    self.code[enter] = Step::Enter(Some(self.code.len()));
                }
                i = r.op + 1;
            } else {
                if word(tokens, i + 1) == "{" || word(tokens, i + 1) == "$" {
                    return Err(Error::Feature("macro_metavar_expr"));
                }
                let name = i + 1;
                if word(tokens, i + 2) != ":" || word(tokens, name).is_empty() {
                    return Err(Error::Definition);
                }
                let spec = Spec::read(word(tokens, i + 3))?;
                i += 4;
                preceding.push(spec);
                if self
                    .variables
                    .insert(tokens[name].spelling.clone(), (spec, path.clone()))
                    .is_some()
                {
                    return Err(Error::Definition);
                }
                empty &= spec == Spec::Opaque(Fragment::Vis);
                self.code.push(Step::Bind(offset + name, spec));
            }
        }
        Ok(empty)
    }
}

#[derive(Clone, Default)]
struct Thread {
    pc: usize,
    path: Vec<usize>,
    log: Option<usize>,
}

struct Entry<'a> {
    prev: Option<usize>,
    path: Vec<usize>,
    event: Event<'a>,
}

enum Event<'a> {
    Capture(&'a str, Range<usize>),
    // Record the count even if every nested repetition was empty.
    Count(usize, usize),
}

#[derive(Default)]
struct Bindings<'a> {
    values: BTreeMap<(&'a str, Vec<usize>), Range<usize>>,
    counts: BTreeMap<usize, BTreeMap<Vec<usize>, usize>>,
}

impl Bindings<'_> {
    fn rows(&self, level: usize, path: &[usize]) -> usize {
        self.counts
            .get(&level)
            .and_then(|rows| rows.get(path))
            .copied()
            .unwrap_or(0)
    }

    fn capture(&self, name: &str, depth: usize, path: &[usize]) -> Result<Range<usize>, Error> {
        let key = path.get(..depth).ok_or(Error::Repetition)?.to_vec();
        self.values.get(&(name, key)).cloned().ok_or(Error::Repetition)
    }
}

impl Program {
    fn run<'a>(
        &self,
        body: &'a [Piece],
        args: &[Piece],
        edition: Edition,
        features: &BTreeSet<&str>,
        buffer: &mut Option<TokenBuffer>,
        budget: &mut Budget,
    ) -> Result<Option<Bindings<'a>>, Error> {
        let mut threads = vec![Thread::default()];
        let mut log = Vec::new();
        let mut at = 0;
        // Each round consumes a token or an empty visibility. The step budget bounds empty cycles.
        loop {
            let mut next = Vec::new();
            let mut capture = None;
            let mut done = None;
            let token = args.get(at);
            let width = compound(&args[at..]);
            while let Some(mut t) = threads.pop() {
                budget.charge(1)?;
                if threads.len() + next.len() >= THREADS || log.len() >= 65_536 {
                    return Err(Error::Limit);
                }
                let Some(step) = self.code.get(t.pc) else {
                    if token.is_none() && done.replace(t).is_some() {
                        return Err(Error::Ambiguous);
                    }
                    continue;
                };
                t.pc += 1;
                match *step {
                    Step::Token(ref range) => {
                        let p = &body[range.clone()];
                        if token.is_some()
                            && p.len() == width
                            && p.iter()
                                .zip(&args[at..at + width])
                                .all(|(p, a)| a.invisible.is_none() && p.text() == a.text())
                        {
                            next.push(t);
                        }
                        continue;
                    }
                    Step::Bind(index, spec) => {
                        let name = body[index].text();
                        if spec == Spec::Opaque(Fragment::Vis)
                            && token.is_none_or(|a| a.text() != "pub" && a.invisible.is_none())
                        {
                            log.push(Entry {
                                prev: t.log,
                                path: t.path.clone(),
                                event: Event::Capture(name, at..at),
                            });
                            t.log = Some(log.len() - 1);
                        } else {
                            if spec.starts(&args[at..], edition) && capture.replace((t, name, spec)).is_some() {
                                return Err(Error::Ambiguous);
                            }
                            continue;
                        }
                    }
                    Step::Enter(skip) => {
                        if let Some(pc) = skip {
                            threads.push(Thread { pc, ..t.clone() });
                        }
                        t.path.push(0);
                    }
                    Step::Exit(level, again) => {
                        if let Some(pc) = again {
                            threads.push(Thread { pc, ..t.clone() });
                        }
                        let count = t.path.pop().ok_or(Error::Definition)? + 1;
                        log.push(Entry {
                            prev: t.log,
                            path: t.path.clone(),
                            event: Event::Count(level, count),
                        });
                        t.log = Some(log.len() - 1);
                        // Skip the separator and jump instruction.
                        t.pc += if matches!(self.code.get(t.pc), Some(Step::Again(_))) {
                            1
                        } else {
                            2
                        };
                    }
                    Step::Again(start) => {
                        *t.path.last_mut().ok_or(Error::Definition)? += 1;
                        t.pc = start;
                    }
                }
                threads.push(t);
            }
            if let Some(t) = done {
                let mut bindings = Bindings::default();
                let mut tail = t.log;
                while let Some(i) = tail {
                    let entry = &log[i];
                    match &entry.event {
                        Event::Capture(name, input) => {
                            bindings.values.insert((name, entry.path.clone()), input.clone());
                        }
                        Event::Count(level, count) => {
                            bindings
                                .counts
                                .entry(*level)
                                .or_default()
                                .insert(entry.path.clone(), *count);
                        }
                    }
                    tail = entry.prev;
                }
                return Ok(Some(bindings));
            }
            if let Some((mut t, name, spec)) = capture {
                if !next.is_empty() {
                    return Err(Error::Ambiguous);
                }
                let length = match spec {
                    Spec::Tree if args[at].open() => group_end(args, at)? + 1 - at,
                    Spec::Tree => compound(&args[at..]),
                    Spec::Ident | Spec::Lifetime => 1,
                    Spec::Opaque(
                        Fragment::Meta
                        | Fragment::Vis
                        | Fragment::Literal
                        | Fragment::Block
                        | Fragment::Item
                        | Fragment::Stmt,
                    ) if args[at].invisible.is_some() => group_end(args, at)? + 1 - at,
                    Spec::Opaque(f) => {
                        let input = match buffer {
                            Some(input) => input,
                            None => buffer.insert(
                                TokenBuffer::new(edition, args.iter().map(Piece::input)).map_err(Error::Syntax)?,
                            ),
                        };
                        let consumed = input
                            .fragment_with_features(f, at, |name| features.contains(name))
                            .map_err(|e| {
                                let index = input.indices(e.range.start..usize::MAX).start;
                                let mut span = args[index.min(args.len() - 1)].span();
                                if index == args.len() {
                                    span.range.start = span.range.end
                                }
                                Error::Fragment(f, span, e.reason)
                            })?;
                        budget.charge(consumed)?;
                        consumed
                    }
                };
                if length == 0 {
                    return Err(Error::Definition);
                }
                log.push(Entry {
                    prev: t.log,
                    path: t.path.clone(),
                    event: Event::Capture(name, at..at + length),
                });
                t.log = Some(log.len() - 1);
                next.push(t);
                at += length;
            } else if next.is_empty() {
                return Ok(None);
            } else {
                at += width;
            }
            threads = next;
        }
    }
}

fn compound(tokens: &[Piece]) -> usize {
    use rsc_syntax::stream::Spacing;
    let joint = |i: usize| tokens.get(i).is_some_and(|p| p.spacing == Spacing::Joint);
    if tokens.len() < 2 || !joint(0) {
        return 1;
    }
    let pair = (word(tokens, 0), word(tokens, 1));
    if joint(1)
        && matches!(
            (pair, word(tokens, 2)),
            ((">", ">") | ("<", "<") | (".", "."), "=") | ((".", "."), ".")
        )
    {
        return 3;
    }
    if matches!(
        pair,
        (":", ":")
            | ("=", ">")
            | ("-", ">")
            | ("<", "-")
            | (".", ".")
            | ("<", "<")
            | (">", ">")
            | ("&", "&")
            | ("|", "|")
            | (
                "+" | "-" | "*" | "/" | "%" | "^" | "&" | "|" | "=" | "!" | "<" | ">",
                "="
            )
    ) {
        2
    } else {
        1
    }
}

pub(super) struct Match {
    pub observation: Option<super::Observation>,
    pub arm: usize,
    pub captures: Vec<Capture>,
    pub combinations: Vec<super::origins::Combination>,
    pub output: Vec<Piece>,
}

struct Template<'a, 'b, 'c> {
    program: &'b Program,
    bindings: Bindings<'a>,
    args: &'b [Piece],
    call: &'b Caller,
    output: Vec<Piece>,
    lengths: Vec<usize>,
    combinations: Vec<super::origins::Combination>,
    budget: &'b mut Budget<'c>,
}

impl Template<'_, '_, '_> {
    fn emit(&mut self, mut piece: Piece, slot: usize, path: &[usize], variable: Option<&str>) -> Result<(), Error> {
        if self.output.len() >= 1 << 20 {
            return Err(Error::Limit);
        }
        self.budget.emit(&piece)?;
        piece.derive(self.call, slot, path, variable);
        self.output.push(piece);
        Ok(())
    }

    fn write(&mut self, tokens: &[Piece], offset: usize, path: &mut Vec<usize>) -> Result<(), Error> {
        if path.len() > DEPTH {
            return Err(Error::Limit);
        }
        let mut i = 0;
        while i < tokens.len() {
            self.budget.charge(1)?;
            let slot = offset + i;
            if word(tokens, i) != "$" {
                self.emit(tokens[i].clone(), slot, path, None)?;
                i += 1;
                continue;
            }
            let name = word(tokens, i + 1);
            if name == "(" {
                let r = repeat(tokens, i)?;
                let mut count = None;
                let body = &tokens[r.body.clone()];
                self.budget.charge(body.len())?;
                // An escaped dollar belongs to a later expansion. Its neighbour cannot drive this one.
                let mut scan = body.iter();
                while let Some(token) = scan.next() {
                    if token.text() == "$"
                        && let Some(variable) = scan.next()
                        && let Some((_, levels)) = self.program.variables.get(variable.text())
                        && let Some(&level) = levels.get(path.len())
                    {
                        let n = self.bindings.rows(level, path);
                        if count.replace(n).is_some_and(|prev| prev != n) {
                            return Err(Error::Repetition);
                        }
                    }
                }
                let n = count.ok_or(Error::Repetition)?;
                if n == 0 && word(tokens, r.op) == "+" || n > 1 && word(tokens, r.op) == "?" {
                    return Err(Error::Repetition);
                }
                self.lengths.push(n);
                for index in 0..n {
                    if index != 0
                        && let Some(sep) = r.separator
                    {
                        for (j, p) in tokens[sep..r.op].iter().enumerate() {
                            self.emit(p.clone(), offset + sep + j, path, None)?;
                        }
                    }
                    path.push(index);
                    self.write(body, offset + r.body.start, path)?;
                    path.pop();
                }
                self.lengths.pop();
                i = r.op + 1;
            } else if name == "crate" {
                self.emit(tokens[i + 1].clone(), slot, path, None)?;
                let last = self.output.last_mut().ok_or(Error::Definition)?;
                let step = last.step.as_mut().ok_or(Error::Definition)?;
                Arc::make_mut(step).contribution = super::Contribution::CrateRoot(tokens[i].unit.into());
                i += 2;
            } else if matches!(name, "{" | "$") {
                let expression = self.program.expressions.get(&slot).ok_or(Error::Definition)?;
                self.expression(expression, &tokens[i..], slot, path)?;
                i += expression.width;
            } else {
                // An unbound metavariable can belong to a generated matcher.
                // Pass both tokens through with their own definition sites.
                let Some((spec, levels)) = self.program.variables.get(name) else {
                    let variable = tokens.get(i + 1).ok_or(Error::Definition)?;
                    if !Spec::Ident.starts(&tokens[i + 1..], tokens[i].edition) {
                        return Err(Error::Definition);
                    }
                    self.emit(tokens[i].clone(), slot, path, None)?;
                    self.emit(variable.clone(), slot + 1, path, None)?;
                    i += 2;
                    continue;
                };
                let range = self.bindings.capture(name, levels.len(), path)?;
                let marker = |open| match spec {
                    Spec::Opaque(f) => Some(Piece::marker(&tokens[i], Invisible::MetaVar(*f), open)),
                    _ => None,
                };
                if let Some(p) = marker(true) {
                    self.emit(p, slot, path, Some(name))?;
                }
                for index in range {
                    self.emit(self.args[index].clone(), slot, path, Some(name))?;
                }
                if let Some(p) = marker(false) {
                    self.emit(p, slot, path, Some(name))?;
                }
                i += 2;
            }
        }
        Ok(())
    }
}

pub(super) struct Rules {
    tokens: Vec<Piece>,
    edition: Edition,
    arms: Vec<(Program, Range<usize>)>,
}

impl Rules {
    pub(super) fn compile(source: super::RuleSource, edition: Edition) -> Result<Self, Error> {
        let super::RuleSource { kind, tokens } = source;
        if !kind.legacy && !kind.features.decl_macro {
            return Err(Error::Feature("decl_macro"));
        }
        // The short form has two adjacent groups. Keep the original token offsets in both forms.
        let short = !kind.legacy && word(&tokens, 0) == "(";
        if !kind.legacy && !short && word(&tokens, 0) != "{" {
            return Err(Error::Definition);
        }
        let end = tokens.len().checked_sub(usize::from(!short)).ok_or(Error::Definition)?;
        let body = &tokens[..end];
        let mut arms = Vec::new();
        let mut i = usize::from(!short);
        while i < body.len() {
            if !body[i].open() {
                return Err(Error::Definition);
            }
            let end = group_end(body, i)?;
            let template = if short {
                if word(body, end + 1) != "{" {
                    return Err(Error::Definition);
                }
                end + 1
            } else {
                if word(body, end + 1) != "="
                    || word(body, end + 2) != ">"
                    || compound(&body[end + 1..]) != 2
                    || !body.get(end + 3).is_some_and(Piece::open)
                {
                    return Err(Error::Definition);
                }
                end + 3
            };
            let mut program = Program::default();
            program.compile(&body[i + 1..end], i + 1, &mut Vec::new(), edition, &mut Vec::new())?;
            let close = group_end(body, template)?;
            program.expressions = metavar::compile(&body[template + 1..close], kind.features)?;
            arms.push((program, template + 1..close));
            i = close + 1;
            if i < body.len() {
                if short || word(body, i) != if kind.legacy { ";" } else { "," } {
                    return Err(Error::Definition);
                }
                i += 1;
            }
        }
        if arms.is_empty() {
            return Err(Error::Definition);
        }
        Ok(Self { tokens, edition, arms })
    }

    pub(super) fn expand(
        &self,
        args: &[Piece],
        call: &Caller,
        features: &BTreeSet<&str>,
        budget: &mut Budget,
    ) -> Result<Match, Error> {
        let body = &self.tokens;
        let mut buffer = None;
        for (arm, (program, tokens)) in self.arms.iter().enumerate() {
            if let Some(bindings) = program.run(body, args, self.edition, features, &mut buffer, budget)? {
                let captures = bindings
                    .values
                    .iter()
                    .filter(|_| call.traced())
                    .map(|((name, path), range)| Capture {
                        name: (*name).to_owned(),
                        repetition: path.clone(),
                        inputs: args[range.clone()].iter().map(Piece::span).collect(),
                    })
                    .collect();
                let mut template = Template {
                    program,
                    bindings,
                    args,
                    call,
                    output: Vec::new(),
                    lengths: Vec::new(),
                    combinations: Vec::new(),
                    budget,
                };
                template.write(&body[tokens.clone()], 0, &mut Vec::new())?;
                return Ok(Match {
                    observation: None,
                    arm,
                    captures,
                    combinations: template.combinations,
                    output: template.output,
                });
            }
        }
        Err(Error::NoMatch)
    }
}
