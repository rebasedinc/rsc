//! Match one arm at a time. Only one unopposed fragment transition may enter the Rust parser.

mod metavar;

use super::{Budget, Caller, Capture, Error, Piece, word};
use rsc_syntax::stream::{Fragment, Invisible, TokenBuffer};
use rsc_syntax::{Edition, Kind};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::rc::Rc;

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
        let (text, width) = (p.text(), compound(input));
        let name = matches!(p.kind, Kind::Ident | Kind::RawIdent | Kind::Keyword) || text == "_";
        let lifetime = matches!(p.kind, Kind::Lifetime | Kind::RawLifetime);
        let minus = width == 1 && text == "-";
        let literal = matches!(p.kind, Kind::Literal(_)) || matches!(text, "true" | "false") || minus;
        let twice = width == 2 && word(input, 1) == text;
        let root = twice && text == ":";
        // A type, a pattern and an expression can start with each of these tokens.
        let common = root || matches!(text, "(" | "[") || (width == 1 || twice) && matches!(text, "&" | "<");
        let range = width > 1 && text == ".";
        // The sets are those of `nonterminal_may_begin_with` in the pinned compiler.
        match self {
            Self::Tree => !p.close(),
            Self::Ident => name && text != "_",
            Self::Lifetime => lifetime,
            Self::Opaque(F::Literal) => literal,
            Self::Opaque(F::Meta | F::Path) => name || root,
            Self::Opaque(F::Block) => text == "{",
            Self::Opaque(F::Ty) => match p.kind {
                Kind::Keyword | Kind::ForcedKeyword => {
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
                _ => name || lifetime || common || width == 1 && matches!(text, "?" | "!" | "*"),
            },
            Self::Opaque(F::Pat | F::PatParam) => {
                let or = self == Self::Opaque(F::Pat) && edition >= Edition::E2021;
                let range = range && word(input, width - 1) == ".";
                name || literal || common || range || or && width == 1 && text == "|"
            }
            Self::Opaque(F::Expr | F::Expr2021) => match text {
                "_" | "const" => self == Self::Opaque(F::Expr) && edition >= Edition::E2024,
                _ if p.kind == Kind::Keyword => {
                    matches!(
                        text,
                        "crate"
                            | "self"
                            | "Self"
                            | "super"
                            | "async"
                            | "box"
                            | "break"
                            | "continue"
                            | "do"
                            | "false"
                            | "for"
                            | "gen"
                            | "if"
                            | "loop"
                            | "match"
                            | "move"
                            | "return"
                            | "static"
                            | "true"
                            | "try"
                            | "unsafe"
                            | "while"
                            | "yield"
                    )
                }
                "{" | "#" => true,
                "!" | "*" => width == 1,
                "|" => width == 1 || twice,
                _ => name || lifetime || literal || common || range,
            },
            Self::Opaque(_) => !p.close() && !matches!(text, "," | ";" | "="),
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

/// Whether a `$` starts a variable or a repetition. At the end of a group it is a token as any other.
fn variable(tokens: &[Piece], at: usize) -> bool {
    word(tokens, at) == "$" && tokens.get(at + 1).is_some_and(|next| !next.close())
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

/// The source group can supply the module tree only if the macro returns each input item once, in order.
/// A true configuration predicate changes neither the module path nor the lint levels.
pub(super) fn forwards_modules(args: &[Piece], mut output: &[Piece], cfg: crate::collect::Cfg<'_>) -> bool {
    if !args.iter().any(|p| p.text() == "mod") {
        return false;
    }
    let mut source = args.iter();
    while !output.is_empty() {
        while word(output, 0) == "#" && word(output, 1) == "[" && word(output, 2) == "cfg" && word(output, 3) == "(" {
            let Ok(end) = group_end(output, 3) else { return false };
            let predicate: Vec<_> = output[4..end].iter().map(|p| (p.text(), p.kind)).collect();
            if word(output, end + 1) != "]" || crate::collect::predicate(&predicate, cfg, 0) != Ok(Some(true)) {
                return false;
            }
            output = &output[end + 2..];
        }
        if output.first().and_then(|p| p.invisible) != Some((Invisible::MetaVar(Fragment::Item), true)) {
            return false;
        }
        let Ok(end) = group_end(output, 0) else { return false };
        for piece in &output[1..end] {
            if source
                .next()
                .is_none_or(|p| p.span() != piece.span() || p.text() != piece.text())
            {
                return false;
            }
        }
        output = &output[end + 1..];
    }
    source.next().is_none()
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

// Literal tokens refer to the original definition. Variables and repetitions have their number in the arm.
enum Step {
    Token(Range<usize>),
    Bind(usize, Spec),
    Enter(usize, Option<usize>),
    Exit(Option<usize>),
    Again(usize, usize),
}

struct Variable {
    index: usize,
    spec: Spec,
    /// The repetitions around it, the outermost first.
    levels: Vec<usize>,
}

#[derive(Default)]
struct Program {
    code: Vec<Step>,
    variables: BTreeMap<Rc<str>, Variable>,
    repetitions: usize,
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
            if !variable(tokens, i) {
                empty = false;
                let next = i + compound(&tokens[i..]);
                self.code.push(Step::Token(offset + i..offset + next));
                i = next;
            } else if word(tokens, i + 1) == "(" {
                let r = repeat(tokens, i)?;
                let op = word(tokens, r.op);
                let (enter, level) = (self.code.len(), self.repetitions);
                self.repetitions += 1;
                self.code.push(Step::Enter(level, None));
                path.push(level);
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
                self.code.push(Step::Exit((op != "?").then_some(again)));
                if let Some(separator) = r.separator {
                    self.code.push(Step::Token(offset + separator..offset + r.op));
                }
                self.code.push(Step::Again(level, enter + 1));
                if op != "+" {
                    self.code[enter] = Step::Enter(level, Some(self.code.len()));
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
                let (index, levels) = (self.variables.len(), path.clone());
                let variable = Variable { index, spec, levels };
                if self.variables.insert(tokens[name].spelling.clone(), variable).is_some() {
                    return Err(Error::Definition);
                }
                empty &= spec == Spec::Opaque(Fragment::Vis);
                self.code.push(Step::Bind(index, spec));
            }
        }
        Ok(empty)
    }
}

/// A state of the search: its next step and its last event.
#[derive(Clone, Copy, Default)]
struct Thread {
    pc: usize,
    last: Option<usize>,
}

enum Event {
    /// The tokens of a variable.
    Capture(usize, Range<usize>),
    /// A row of the repetition around it reaches a repetition.
    Enter(usize),
    /// A row of a repetition starts.
    Row(usize),
}

/// The events of all threads, each with the event before it in its thread.
#[derive(Default)]
struct Search {
    threads: Vec<Thread>,
    next: Vec<Thread>,
    log: Vec<(Option<usize>, Event)>,
    buffer: Option<TokenBuffer>,
}

impl Search {
    fn add(&mut self, t: &mut Thread, event: Event) {
        self.log.push((t.last, event));
        t.last = Some(self.log.len() - 1);
    }
}

/// The captures of an arm. A row has its number in all rows of its repetition.
struct Bindings {
    /// The tokens of each variable in each row of the innermost repetition around it.
    values: Vec<Vec<Range<usize>>>,
    /// The first row of each repetition in each row of the repetition around it, and then the number of its rows.
    starts: Vec<Vec<usize>>,
}

impl Bindings {
    fn read(program: &Program, log: &[(Option<usize>, Event)], last: Option<usize>) -> Self {
        let events: Vec<_> = std::iter::successors(last, |i| log[*i].0).collect();
        let mut values = vec![Vec::new(); program.variables.len()];
        let mut starts = vec![Vec::new(); program.repetitions];
        let mut rows = vec![0; program.repetitions];
        for i in events.into_iter().rev() {
            match &log[i].1 {
                Event::Capture(variable, input) => values[*variable].push(input.clone()),
                Event::Enter(level) => starts[*level].push(rows[*level]),
                Event::Row(level) => rows[*level] += 1,
            }
        }
        starts.iter_mut().zip(rows).for_each(|(starts, rows)| starts.push(rows));
        Self { values, starts }
    }

    /// The number of a row, from its index in each of the repetitions around it.
    fn row(&self, levels: &[usize], path: &[usize]) -> Option<usize> {
        let mut levels = levels.iter().zip(path);
        levels.try_fold(0, |row, (level, index)| Some(self.starts[*level].get(row)? + index))
    }

    /// The number of rows of the last repetition in one row of the others.
    fn rows(&self, levels: &[usize], path: &[usize]) -> Option<usize> {
        let (last, outer) = levels.split_last()?;
        let (starts, row) = (&self.starts[*last], self.row(outer, path)?);
        Some(starts.get(row + 1)? - starts[row])
    }

    fn capture(&self, variable: &Variable, path: &[usize]) -> Result<Range<usize>, Error> {
        let row = self.row(
            &variable.levels,
            path.get(..variable.levels.len()).ok_or(Error::Repetition)?,
        );
        let value = row.and_then(|row| self.values[variable.index].get(row));
        value.cloned().ok_or(Error::Repetition)
    }

    /// Each capture of a variable with its index in each repetition.
    fn captures(&self, variable: &Variable) -> impl Iterator<Item = (Vec<usize>, Range<usize>)> {
        self.values[variable.index].iter().enumerate().map(|(mut row, input)| {
            let mut path: Vec<_> = (variable.levels.iter().rev())
                .map(|level| {
                    let starts = &self.starts[*level];
                    let outer = starts.partition_point(|start| *start <= row) - 1;
                    std::mem::replace(&mut row, outer) - starts[outer]
                })
                .collect();
            path.reverse();
            (path, input.clone())
        })
    }
}

impl Program {
    fn run(
        &self,
        body: &[Piece],
        args: &[Piece],
        edition: Edition,
        features: &BTreeSet<&str>,
        search: &mut Search,
        budget: &mut Budget,
    ) -> Result<Option<Bindings>, Error> {
        search.threads.clear();
        search.threads.push(Thread::default());
        search.log.clear();
        let mut at = 0;
        // Each round consumes a token or an empty visibility. The step budget bounds empty cycles.
        loop {
            search.next.clear();
            let mut capture = None;
            let mut done = None;
            let token = args.get(at);
            let width = compound(&args[at..]);
            while let Some(mut t) = search.threads.pop() {
                budget.charge(1)?;
                if search.threads.len() + search.next.len() >= THREADS || search.log.len() >= 65_536 {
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
                            search.next.push(t);
                        }
                        continue;
                    }
                    Step::Bind(variable, spec) => {
                        if spec == Spec::Opaque(Fragment::Vis)
                            && token.is_none_or(|a| a.text() != "pub" && a.invisible.is_none())
                        {
                            search.add(&mut t, Event::Capture(variable, at..at));
                        } else {
                            if spec.starts(&args[at..], edition) && capture.replace((t, variable, spec)).is_some() {
                                return Err(Error::Ambiguous);
                            }
                            continue;
                        }
                    }
                    Step::Enter(level, skip) => {
                        search.add(&mut t, Event::Enter(level));
                        search.threads.extend(skip.map(|pc| Thread { pc, ..t }));
                        search.add(&mut t, Event::Row(level));
                    }
                    Step::Exit(again) => {
                        search.threads.extend(again.map(|pc| Thread { pc, ..t }));
                        // Skip the separator and jump instruction.
                        t.pc += if matches!(self.code.get(t.pc), Some(Step::Again(..))) {
                            1
                        } else {
                            2
                        };
                    }
                    Step::Again(level, start) => {
                        search.add(&mut t, Event::Row(level));
                        t.pc = start;
                    }
                }
                search.threads.push(t);
            }
            if let Some(t) = done {
                return Ok(Some(Bindings::read(self, &search.log, t.last)));
            }
            if let Some((mut t, variable, spec)) = capture {
                if !search.next.is_empty() {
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
                        let input = match &mut search.buffer {
                            Some(input) => input,
                            None => search.buffer.insert(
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
                search.add(&mut t, Event::Capture(variable, at..at + length));
                search.next.push(t);
                at += length;
            } else if search.next.is_empty() {
                return Ok(None);
            } else {
                at += width;
            }
            std::mem::swap(&mut search.threads, &mut search.next);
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

struct Template<'b, 'c> {
    program: &'b Program,
    bindings: Bindings,
    args: &'b [Piece],
    call: &'b Caller,
    output: Vec<Piece>,
    lengths: Vec<usize>,
    combinations: Vec<super::origins::Combination>,
    budget: &'b mut Budget<'c>,
}

impl Template<'_, '_> {
    fn emit(&mut self, piece: &Piece, slot: usize, path: &[usize], variable: Option<&str>) -> Result<(), Error> {
        if self.output.len() >= 1 << 20 {
            return Err(Error::Limit);
        }
        self.budget.emit(piece)?;
        self.output.push(piece.derived(self.call, slot, path, variable));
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
            if !variable(tokens, i) {
                self.emit(&tokens[i], slot, path, None)?;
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
                        && let Some(variable) = self.program.variables.get(variable.text())
                        && let Some(levels) = variable.levels.get(..=path.len())
                    {
                        let n = self.bindings.rows(levels, path).ok_or(Error::Repetition)?;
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
                            self.emit(p, offset + sep + j, path, None)?;
                        }
                    }
                    path.push(index);
                    self.write(body, offset + r.body.start, path)?;
                    path.pop();
                }
                self.lengths.pop();
                i = r.op + 1;
            } else if name == "crate" {
                self.emit(&tokens[i + 1], slot, path, None)?;
                let last = self.output.last_mut().ok_or(Error::Definition)?;
                let step = last.step.as_mut().ok_or(Error::Definition)?;
                Rc::make_mut(step).contribution = super::Contribution::CrateRoot(tokens[i].unit.into());
                i += 2;
            } else if matches!(name, "{" | "$") {
                let expression = self.program.expressions.get(&slot).ok_or(Error::Definition)?;
                self.expression(expression, &tokens[i..], slot, path)?;
                i += expression.width;
            } else {
                // An unbound metavariable can belong to a generated matcher.
                // Pass both tokens through with their own definition sites.
                let Some(known) = self.program.variables.get(name) else {
                    let variable = tokens.get(i + 1).ok_or(Error::Definition)?;
                    if !Spec::Ident.starts(&tokens[i + 1..], tokens[i].edition) {
                        return Err(Error::Definition);
                    }
                    self.emit(&tokens[i], slot, path, None)?;
                    self.emit(variable, slot + 1, path, None)?;
                    i += 2;
                    continue;
                };
                let range = self.bindings.capture(known, path)?;
                let marker = |open| match known.spec {
                    Spec::Opaque(f) => Some(Piece::marker(&tokens[i], Invisible::MetaVar(f), open)),
                    _ => None,
                };
                if let Some(p) = marker(true) {
                    self.emit(&p, slot, path, Some(name))?;
                }
                for piece in &self.args[range] {
                    self.emit(piece, slot, path, Some(name))?;
                }
                if let Some(p) = marker(false) {
                    self.emit(&p, slot, path, Some(name))?;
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
        let mut search = Search::default();
        for (arm, (program, tokens)) in self.arms.iter().enumerate() {
            if let Some(bindings) = program.run(body, args, self.edition, features, &mut search, budget)? {
                let known = program.variables.iter().filter(|_| call.traced());
                let captures = known.flat_map(|(name, variable)| {
                    bindings.captures(variable).map(|(repetition, range)| Capture {
                        name: name.to_string(),
                        repetition,
                        inputs: args[range].iter().map(Piece::span).collect(),
                    })
                });
                let captures = captures.collect();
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
