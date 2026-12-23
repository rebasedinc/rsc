//! The state of one pass: the widths, the texts that the rules found, and the modes of the rules.

use crate::ast::{Ast, Id, K, NONE};
use crate::attrs::rebound;
use crate::observable::Rebound;
use crate::shape::{INFINITE, Indent, Shape};
use crate::text::{Buf, Text, any_byte, pos};
use crate::wide::{Wide, is_mark};
use crate::{Heuristics, Options, ROWS, Row, StyleEdition};
use alloc::vec;
use alloc::vec::Vec;
use rsc_syntax::Edition;

/// The result of a rule: a text, or nothing when the node has no layout in the shape.
pub(crate) type R = Option<Text>;

/// The settings that the rules read, derived from [`Options`] as rustfmt derives them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cfg {
    /// `max_width`.
    pub(crate) max: usize,
    /// The width of each [`Row`].
    rows: [usize; ROWS],
    /// `tab_spaces`.
    pub(crate) tab: usize,
    /// The columns of a tab character in an indentation, with `hard_tabs`.
    pub(crate) hard: Option<usize>,
    /// `comment_width`.
    pub(crate) comment: usize,
    /// `use_field_init_shorthand`.
    pub(crate) short_fields: bool,
    /// `merge_derives`.
    pub(crate) derive_lists: bool,
    /// `match_block_trailing_comma`.
    pub(crate) block_commas: bool,
    /// Style edition 2024.
    pub(crate) e24: bool,
    options: Options,
}

impl Cfg {
    pub(crate) fn new(options: Options) -> Self {
        Self::with(options, options.width.max_width())
    }

    /// The same settings with another `max_width`. The width of each row follows it.
    pub(crate) fn with_max(self, max: usize) -> Self {
        Self::with(self.options, max)
    }

    fn with(options: Options, max: usize) -> Self {
        let mut rows = match options.width.heuristics {
            Heuristics::Default => scaled(max),
            Heuristics::Max => [max; ROWS],
            // Rustfmt uses `usize::MAX` for four widths. A bound far past any line keeps the sums finite.
            Heuristics::Off => [FREE, FREE, 0, 0, FREE, FREE, 0, 0],
        };
        for (row, columns) in rows.iter_mut().zip(options.width.rows) {
            *row = columns.map_or(*row, |columns| max.min(columns.into()));
        }
        Self {
            max,
            rows,
            tab: options.tab_spaces.get(),
            hard: options.hard_tabs.then(|| options.tab_spaces.get()),
            comment: options.comment_width.min(max),
            short_fields: options.use_field_init_shorthand,
            derive_lists: options.merge_derives,
            block_commas: options.match_block_trailing_comma,
            e24: options.style_edition == StyleEdition::E2024,
            options,
        }
    }

    /// The columns that a row can have.
    pub(crate) fn row(&self, row: Row) -> usize {
        self.rows[row as usize]
    }
}

/// A width without a limit.
const FREE: usize = 1 << 20;

/// `WidthHeuristics::scaled` of pinned rustfmt: it rounds the ratio to tenths and each width to a column in `f32`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "positive values below 256, rounded as `f32::round` rounds them"
)]
fn scaled(max: usize) -> [usize; ROWS] {
    // Round half away from zero without the error of adding 0.5 in `f32`.
    let round = |x: f32| x as usize + usize::from(x - (x as usize) as f32 >= 0.5);
    let ratio = if max > 100 {
        round(max as f32 / 100.0 * 10.0) as f32 / 10.0
    } else {
        1.0
    };
    [60.0, 70.0, 18.0, 35.0, 60.0, 60.0, 50.0, 50.0].map(|base: f32| round(base * ratio))
}

/// The one-row text of a node.
#[derive(Clone, Copy, Debug)]
enum Flat {
    Unknown,
    No,
    /// The text, its columns and the columns that its rule needs behind it. No shape has 255 columns.
    Yes(Text, u8, u8),
}

#[derive(Clone, Copy, Debug)]
struct Entry<V> {
    id: Id,
    shape: Shape,
    flags: u8,
    value: V,
    /// The older entry of the same node.
    next: u32,
}

/// What the rules found for a node, a shape and the modes.
#[derive(Debug)]
pub(crate) struct Memo<V> {
    /// The newest entry of each node.
    heads: Vec<u32>,
    entries: Vec<Entry<V>>,
}

impl<V> Default for Memo<V> {
    fn default() -> Self {
        Self {
            heads: Vec::new(),
            entries: Vec::new(),
        }
    }
}

impl<V: Copy> Memo<V> {
    pub(crate) fn get(&self, id: Id, shape: Shape, flags: u8) -> Option<V> {
        let mut at = *self.heads.get(id as usize)?;
        while let Some(e) = self.entries.get(at as usize) {
            if e.shape == shape && e.flags == flags {
                return Some(e.value);
            }
            at = e.next;
        }
        None
    }

    /// Add an entry. It hides an older one with the same key.
    pub(crate) fn insert(&mut self, id: Id, shape: Shape, flags: u8, value: V) {
        if self.heads.len() <= id as usize {
            self.heads.resize(id as usize + 1, NONE);
        }
        let next = core::mem::replace(&mut self.heads[id as usize], pos(self.entries.len()));
        self.entries.push(Entry {
            id,
            shape,
            flags,
            value,
            next,
        });
    }

    fn truncate(&mut self, len: usize) {
        while self.entries.len() > len
            && let Some(e) = self.entries.pop()
        {
            self.heads[e.id as usize] = e.next;
        }
    }
}

/// The finished texts of the nodes.
#[derive(Debug, Default)]
pub(crate) struct Tables {
    /// The one-row texts outside and inside macro calls. Empty until the first use.
    flat: Vec<Flat>,
    /// The places of `flat` in the order of their first use.
    known: Vec<u32>,
    pub(crate) memo: Memo<R>,
    /// The results of the search for rows past the limit.
    pub(crate) wide: Memo<Wide>,
}

/// The sizes of the buffer and of the tables. Everything behind them belongs to one item.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mark {
    text: usize,
    clips: usize,
    tables: [[usize; 3]; 2],
}

/// The bytes that the texts and the table of one item can use.
pub(crate) const MOST_BYTES: usize = 1 << 28;

/// The layouts that a source can ask for: a fixed number, and more for each byte. The files of 1,783 published crates
/// need two for each byte at most.
const FIXED_STEPS: usize = 100_000;
const STEPS_FOR_A_BYTE: usize = 64;

/// The rules that can call each other. This number keeps them on the 2 MiB stack of a thread.
const MOST_RULES: usize = 512;

/// The rule of a node.
pub(crate) type Rule<'a> = fn(&mut Engine<'a>, Id, Shape) -> R;

/// The state of one source.
pub(crate) struct Engine<'a> {
    pub(crate) ast: &'a Ast<'a>,
    pub(crate) buf: Buf<'a>,
    pub(crate) cfg: Cfg,
    /// The edition of the source.
    pub(crate) edition: Edition,
    pub(crate) tables: Tables,
    /// The texts of the rules that change no token.
    pub(crate) exact_tables: Tables,
    /// The number of layouts that the source can still ask for. At 0 the pass has no result.
    pub(crate) steps: usize,
    /// The rules that wait for the result of another one.
    pub(crate) depth: usize,
    /// A macro can read each token of this part.
    pub(crate) exact: bool,
    /// The close parenthesis of a derive list that no macro reads.
    pub(crate) free: u32,
    /// The names in a macro definition that can stand for something else than an expression.
    pub(crate) opaque: Vec<Vec<u8>>,
    /// The rules run without a width and accept only one row.
    pub(crate) flat_mode: bool,
    /// A macro can read the items, so the imports keep their places.
    pub(crate) keep_order: bool,
    /// The macros of the prelude that the file binds to other macros.
    pub(crate) rebound: Rebound,
    /// The first part of the innermost chain with more parts.
    pub(crate) receiver: Id,
    /// The columns that the rule of a one-row text needs behind it.
    pub(crate) slack: usize,
    pub(crate) in_macro: bool,
    pub(crate) one_line_chain: bool,
    /// The source is the body of a macro definition. This part of it is not in a function or a closure.
    pub(crate) definition: bool,
    /// The source is the body of a macro definition. Its empty statements stay.
    pub(crate) in_definition: bool,
    /// A macro call or a comment has no layout. A macro definition with such a body keeps its source.
    pub(crate) lost: bool,
    /// The macros and the attributes that keep their source here.
    pub(crate) skip_macros: Vec<&'a [u8]>,
    pub(crate) skip_attrs: Vec<&'a [u8]>,
    /// The statement is a part of another one.
    pub(crate) nested: bool,
    /// Rustfmt keeps the source of the statement, so its layout does not repeat the errors of rustfmt.
    pub(crate) kept_by_rustfmt: bool,
    /// A part that is too wide gets a stand-in. See `wide.rs`.
    pub(crate) relaxed: bool,
    /// The columns past the limit that a part can have.
    pub(crate) allow: usize,
    /// The smallest number of columns that a part asked for in vain.
    pub(crate) need: usize,
    /// The real texts of the stand-ins.
    pub(crate) clips: Vec<Text>,
    /// The source has a byte that a stand-in uses.
    pub(crate) has_marks: bool,
}

impl<'a> Engine<'a> {
    pub(crate) fn new(ast: &'a Ast<'a>, cfg: Cfg, edition: Edition) -> Self {
        Self {
            ast,
            buf: Buf::new(ast.src, &cfg),
            cfg,
            edition,
            tables: Tables::default(),
            exact_tables: Tables::default(),
            steps: ast
                .src
                .len()
                .saturating_mul(STEPS_FOR_A_BYTE)
                .saturating_add(FIXED_STEPS),
            depth: 0,
            exact: false,
            free: NONE,
            opaque: Vec::new(),
            flat_mode: false,
            keep_order: false,
            rebound: rebound(ast, edition),
            receiver: NONE,
            slack: 0,
            in_macro: false,
            one_line_chain: false,
            definition: false,
            in_definition: false,
            lost: false,
            skip_macros: Vec::new(),
            skip_attrs: Vec::new(),
            nested: false,
            kept_by_rustfmt: false,
            relaxed: false,
            allow: 0,
            need: usize::MAX,
            clips: Vec::new(),
            has_marks: any_byte(ast.src, is_mark),
        }
    }

    pub(crate) fn kind(&self, id: Id) -> K {
        self.ast.nodes[id as usize].kind
    }

    /// Count one layout. False when the source used all of them, or when an item used its bytes. Then the rules stop,
    /// and the pass has no result.
    pub(crate) fn step(&mut self) -> bool {
        let entries = self.tables.memo.entries.len() + self.tables.wide.entries.len();
        let bytes = self.buf.out.len() + entries * size_of::<Entry<Wide>>();
        self.steps = if bytes > MOST_BYTES {
            0
        } else {
            self.steps.saturating_sub(1)
        };
        self.steps > 0
    }

    /// The modes that change the text of a node in one shape.
    pub(crate) fn mode_flags(&self) -> u8 {
        u8::from(self.one_line_chain) | u8::from(self.in_macro) << 1 | u8::from(self.kept_by_rustfmt) << 2
    }

    /// Run a rule. Too many rules in each other use up the source's layouts.
    pub(crate) fn run(&mut self, id: Id, shape: Shape, rule: Rule<'a>) -> R {
        if self.depth == MOST_RULES {
            self.steps = 0;
            return None;
        }
        self.depth += 1;
        let r = rule(self, id, shape);
        self.depth -= 1;
        r
    }

    /// Is the layout of a node in a shape known, also when it is nothing?
    pub(crate) fn is_known(&self, id: Id, shape: Shape) -> bool {
        match self.tables.flat.get(2 * id as usize + usize::from(self.in_macro)) {
            None | Some(Flat::Unknown) => return false,
            Some(Flat::Yes(_, columns, slack)) if usize::from(*columns) + usize::from(*slack) <= shape.width => {
                return true;
            }
            Some(_) => {}
        }
        let flags = self.mode_flags();
        if self.flat_mode {
            true
        } else if self.relaxed {
            let found = self.tables.wide.get(id, shape, flags);
            found.is_some_and(|w| !matches!(w, Wide::Next(n) if n <= self.allow))
        } else {
            self.tables.memo.get(id, shape, flags).is_some()
        }
    }

    /// The layout of a node: its one-row text when that fits, or the text of its rule.
    pub(crate) fn layout(&mut self, id: Id, shape: Shape, rule: Rule<'a>) -> R {
        if let Some((t, columns, slack)) = self.flat_of(id, rule)
            && columns + slack <= shape.width
        {
            return Some(t);
        }
        if self.flat_mode || !self.step() {
            return None;
        }
        let flags = self.mode_flags();
        if self.relaxed {
            return self.search(id, shape, flags, rule);
        }
        if let Some(r) = self.tables.memo.get(id, shape, flags) {
            return r;
        }
        let r = self.run(id, shape, rule);
        self.tables.memo.insert(id, shape, flags, r);
        r
    }

    /// The one-row text of a node, its columns and its slack.
    pub(crate) fn flat_of(&mut self, id: Id, rule: Rule<'a>) -> Option<(Text, usize, usize)> {
        if self.tables.flat.is_empty() {
            self.tables.flat = vec![Flat::Unknown; 2 * self.ast.nodes.len()];
        }
        let at = 2 * id as usize + usize::from(self.in_macro);
        match self.tables.flat[at] {
            Flat::Yes(t, columns, slack) => {
                let slack = usize::from(slack);
                self.slack = self.slack.max(slack);
                return Some((t, usize::from(columns), slack));
            }
            Flat::No => return None,
            Flat::Unknown => self.tables.known.push(pos(at)),
        }
        let outer = core::mem::replace(&mut self.slack, 0);
        let mode = core::mem::replace(&mut self.flat_mode, true);
        // Each mode reads this text.
        let t = self.strictly(|e| e.run(id, Shape::indented(INFINITE, Indent::new(0)), rule));
        self.flat_mode = mode;
        let slack = core::mem::replace(&mut self.slack, outer);
        let columns = t.filter(|t| !self.buf.is_multi(*t)).map(|t| self.buf.width(t));
        if let (Some(t), Some(columns)) = (t, columns)
            && let Ok(columns) = u8::try_from(columns)
            && usize::from(columns) <= self.cfg.max
        {
            // The real rule gives a part the room of a nested row. A wide tab leaves less there than the one row.
            let slack = u8::try_from(slack + self.cfg.tab.saturating_sub(4)).unwrap_or(u8::MAX);
            self.tables.flat[at] = Flat::Yes(t, columns, slack);
            self.slack = outer.max(slack.into());
            return Some((t, columns.into(), slack.into()));
        }
        self.tables.flat[at] = Flat::No;
        None
    }

    /// The state in front of an item.
    pub(crate) fn mark(&self) -> Mark {
        let sizes = |t: &Tables| [t.known.len(), t.memo.entries.len(), t.wide.entries.len()];
        Mark {
            text: self.buf.out.len(),
            clips: self.clips.len(),
            tables: [sizes(&self.tables), sizes(&self.exact_tables)],
        }
    }

    /// Forget the texts of an item. The caller has written its layout.
    pub(crate) fn release(&mut self, mark: Mark) {
        self.buf.out.truncate(mark.text);
        self.clips.truncate(mark.clips);
        for (tables, [known, memo, wide]) in [&mut self.tables, &mut self.exact_tables].into_iter().zip(mark.tables) {
            for at in tables.known.drain(known..) {
                tables.flat[at as usize] = Flat::Unknown;
            }
            tables.memo.truncate(memo);
            tables.wide.truncate(wide);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Cfg, Engine};
    use crate::ast::{Ast, N};
    use crate::{Options, StyleEdition};
    use rsc_syntax::{Edition, parse};

    /// A pass that uses up its budget has no result. A rule that stops early could return a text without some tokens.
    #[test]
    fn a_small_budget_gives_nothing_or_the_complete_text() {
        let source = b"macro_rules! m { ($a:expr) => { f($a, [1, 2], |x| x + 1) }; }
#[derive(Clone)] struct S { a: u8, b: Vec<u8> }
fn f() { let value = first(second, third.fourth().fifth(|x| { match x { A => b, _ => c } }))?; println!(\"{}\", a + b); }";
        let tree = parse(source, Edition::E2021);
        let mut ast = Ast::new(&tree);
        let file = ast.file(N::new(tree.root()));
        let format = |steps| {
            let mut engine = Engine::new(&ast, Cfg::new(Options::new(StyleEdition::E2024)), Edition::E2021);
            engine.steps = steps;
            (engine.format_file(file), steps.saturating_sub(engine.steps))
        };
        let (complete, used) = format(usize::MAX);
        assert!(complete.is_some());
        for steps in 0..=used {
            assert_eq!(format(steps).0, None, "{steps} of {used}");
        }
        assert_eq!(format(used + 1).0, complete);
    }
}
