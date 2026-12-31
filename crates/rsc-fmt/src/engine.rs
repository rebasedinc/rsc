//! The state of one pass: the widths, the texts that the rules found, and the modes of the rules.

use crate::macros::rebound;
use crate::observable::Rebound;
use crate::shape::{INFINITE, Indent, Shape};
use crate::text::{Buf, Text, any_byte, pos};
use crate::wide::{Wide, is_mark};
use crate::{Heuristics, Options, ROWS, Row, SeparatorPlace, StyleEdition, TrailingComma};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;
use rsc_syntax::Edition;
use rsc_syntax::ast::{Ast, Id, K, NONE};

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
    /// Style edition 2024.
    pub(crate) e24: bool,
    /// A binary operator starts the next row.
    pub(crate) front: bool,
    /// `trailing_comma`.
    pub(crate) trailing: TrailingComma,
    /// `colon_spaces`: the colon in front of a type, a bound or the value of a field, with its spaces.
    pub(crate) colon: &'static str,
    /// The `=` in a type.
    pub(crate) equals: &'static str,
    /// The settings that a rule reads as they are.
    pub(crate) options: Options,
}

impl Cfg {
    pub(crate) fn new(options: Options) -> Self {
        Self::with(options, options.width.max_width())
    }

    /// Can a comment get new rows? With `format_code_in_doc_comments`, only the documentation can.
    pub(crate) fn fills_comments(&self, doc: bool) -> bool {
        let options = &self.options;
        options.wrap_comments || options.normalize_comments || doc && options.format_code_in_doc_comments.is_some()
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
            e24: options.style_edition == StyleEdition::E2024,
            front: options.binop_separator == SeparatorPlace::Front,
            trailing: options.trailing_comma,
            colon: match (options.space_before_colon, options.space_after_colon) {
                (true, true) => " : ",
                (true, false) => " :",
                (false, true) => ": ",
                (false, false) => ":",
            },
            equals: if options.compressed_types { "=" } else { " = " },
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
    reason = "positive values below 65,536, rounded as `f32::round` rounds them"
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
    /// The text, its columns and the columns that its rule needs behind it.
    Yes(Text, u16, u8),
}

/// The shape and mode of one layout.
type Key = (Shape, u8);

/// Most nodes need one result. Allocate a tree only for nodes that need different layouts.
#[derive(Debug)]
enum Layouts {
    One(Key, Wide),
    Many(BTreeMap<Key, Wide>),
}

/// What the rules found for one node.
#[derive(Clone, Copy, Debug)]
struct Slot {
    /// The one-row texts outside and inside macro calls, and the same two in the mode that changes no token.
    flat: [Flat; 4],
    /// The index of the layouts of this node.
    entry: u32,
}

/// The finished texts of the open items. An item has its slots and entries behind those of the item around it.
#[derive(Debug, Default)]
pub(crate) struct Tables {
    slots: Vec<Slot>,
    entries: Vec<Layouts>,
    /// Charge each write to the byte limit, including replacements.
    writes: usize,
    /// The first node of the innermost item, and its slot.
    first: (Id, usize),
}

impl Tables {
    /// The slot of a node. A rule asks only for the nodes of its item.
    fn place(&self, id: Id) -> usize {
        let (first, slot) = self.first;
        assert!(first <= id, "node {id} stands in front of its item at {first}");
        slot + (id - first) as usize
    }

    fn slot(&mut self, id: Id) -> &mut Slot {
        let at = self.place(id);
        if self.slots.len() <= at {
            let flat = [Flat::Unknown; 4];
            self.slots.resize(at + 1, Slot { flat, entry: NONE });
        }
        &mut self.slots[at]
    }

    /// Did a rule write the node?
    pub(crate) fn has(&self, id: Id) -> bool {
        let slot = self.slots.get(self.place(id));
        slot.is_some_and(|slot| slot.entry != NONE || slot.flat.iter().any(|t| !matches!(t, Flat::Unknown)))
    }

    pub(crate) fn get(&self, id: Id, shape: Shape, flags: u8) -> Option<Wide> {
        let at = self.slots.get(self.place(id))?.entry;
        let key = (shape, flags);
        match self.entries.get(at as usize)? {
            Layouts::One(k, found) => (*k == key).then_some(*found),
            Layouts::Many(map) => map.get(&key).copied(),
        }
    }

    /// A search can revise a pending result many times. Keep only the latest answer.
    pub(crate) fn insert(&mut self, id: Id, shape: Shape, flags: u8, found: Wide) {
        self.writes += 1;
        let key = (shape, flags);
        let at = self.slot(id).entry;
        if at == NONE {
            self.slot(id).entry = pos(self.entries.len());
            self.entries.push(Layouts::One(key, found));
            return;
        }
        let layouts = &mut self.entries[at as usize];
        match layouts {
            Layouts::One(k, value) if *k == key => *value = found,
            Layouts::One(k, value) => *layouts = Layouts::Many(BTreeMap::from([(*k, *value), (key, found)])),
            Layouts::Many(map) => {
                map.insert(key, found);
            }
        }
    }
}

/// The sizes of the buffer and of the tables in front of an item, and the place of the item around it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mark {
    text: usize,
    clips: usize,
    entries: usize,
    writes: usize,
    outer: (Id, usize),
}

/// The bytes that the texts and the table of one item can use.
pub(crate) const MOST_BYTES: usize = 1 << 28;

/// The layouts that an item can ask for: a fixed number for each item in it, and more for each byte. The files of 1,783
/// published crates need two for each byte at most.
const STEPS_FOR_AN_ITEM: usize = 100_000;
const STEPS_FOR_A_BYTE: usize = 64;

fn most_steps(items: usize, bytes: usize) -> usize {
    let items = items.saturating_mul(STEPS_FOR_AN_ITEM);
    bytes.saturating_mul(STEPS_FOR_A_BYTE).saturating_add(items)
}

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
    /// The number of layouts that the item can still ask for. At 0 it has no layout.
    pub(crate) steps: usize,
    /// The start of each item that keeps its source, because it used all its layouts.
    pub(crate) over: BTreeSet<u32>,
    /// The rules that wait for the result of another one.
    pub(crate) depth: usize,
    /// A macro can read each token of this part.
    pub(crate) exact: bool,
    /// The names in a macro definition that can stand for something else than an expression.
    pub(crate) opaque: Vec<Vec<u8>>,
    /// The rules run without a width and accept only one row.
    pub(crate) flat_mode: bool,
    /// The macros of the prelude that the file binds to other macros.
    pub(crate) rebound: Rebound,
    /// The macros that the file defines, when an import asked for them.
    pub(crate) macros: Option<BTreeSet<&'a [u8]>>,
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
    /// The spaces between two tokens with a comment that no rule of the item placed.
    pub(crate) loose: BTreeSet<(u32, u32)>,
    /// The nodes that take the comments of such a space next to them.
    pub(crate) adopted: BTreeMap<Id, (u32, u32)>,
    /// The nodes that tried to take the comments behind a position: their number and the last one.
    pub(crate) tried: BTreeMap<u32, (usize, Id)>,
    /// The nodes around the current rule that take a comment, each with its space.
    pub(crate) outside: Vec<(Id, (u32, u32))>,
    /// The macros and the attributes that keep their source here.
    pub(crate) skip_macros: Vec<&'a [u8]>,
    pub(crate) skip_attrs: Vec<&'a [u8]>,
    /// rustfmt measures the rows of the statement, because it is a part of a chain, a macro call or a value behind `=`.
    pub(crate) measured: bool,
    /// Rustfmt keeps the source of the statement, so its layout does not repeat the errors of rustfmt.
    pub(crate) kept_by_rustfmt: bool,
    /// The rules count the columns that rustfmt forgets.
    pub(crate) counts_all: bool,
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
            steps: most_steps(ast.items.len() + 1, ast.src.len()),
            over: BTreeSet::new(),
            depth: 0,
            exact: false,
            opaque: Vec::new(),
            flat_mode: false,
            rebound: rebound(ast, edition),
            macros: None,
            receiver: NONE,
            slack: 0,
            in_macro: false,
            one_line_chain: false,
            definition: false,
            in_definition: false,
            lost: false,
            loose: BTreeSet::new(),
            adopted: BTreeMap::new(),
            tried: BTreeMap::new(),
            outside: Vec::new(),
            skip_macros: Vec::new(),
            skip_attrs: Vec::new(),
            measured: false,
            kept_by_rustfmt: false,
            counts_all: false,
            relaxed: false,
            allow: 0,
            need: usize::MAX,
            clips: Vec::new(),
            has_marks: any_byte(ast.src, is_mark),
        }
    }

    /// The colon in front of a text.
    pub(crate) fn colon(&self, t: Text) -> &'static str {
        self.colon_of(self.buf.get(t).starts_with(b":"))
    }

    /// `a:::b` does not parse, so a path that starts at the root has a space behind the colon.
    pub(crate) fn colon_of(&self, is_root: bool) -> &'static str {
        match self.cfg.colon {
            ":" if is_root => ": ",
            " :" if is_root => " : ",
            colon => colon,
        }
    }

    pub(crate) fn kind(&self, id: Id) -> K {
        self.ast.nodes[id as usize].kind
    }

    /// The layouts that an item can ask for. They count for the items around it too, which can have several layouts.
    pub(crate) fn steps_of(&self, id: Id) -> usize {
        let (n, first) = (self.ast.get(id), self.ast.item_of(id).first);
        // The items in an item are in front of it.
        let items = self.ast.items[..=n.a as usize].iter().rev();
        most_steps(
            items.take_while(|item| item.first >= first).count(),
            (n.hi - n.lo) as usize,
        )
    }

    /// Count one layout. False when the item used all of them, or all its bytes. Then the rules stop.
    pub(crate) fn step(&mut self) -> bool {
        let bytes = self.buf.out.len() + self.tables.writes * size_of::<(Id, Shape, u8, Wide)>();
        self.steps = if bytes > MOST_BYTES {
            0
        } else {
            self.steps.saturating_sub(1)
        };
        self.steps > 0
    }

    /// The rule of a [`K::Deep`]: the item has no layout.
    pub(crate) fn too_deep(&mut self) -> R {
        self.steps = 0;
        None
    }

    /// The modes that change the text of a node in one shape.
    pub(crate) fn mode_flags(&self) -> u8 {
        u8::from(self.one_line_chain)
            | u8::from(self.in_macro) << 1
            | u8::from(self.kept_by_rustfmt) << 2
            | u8::from(self.exact) << 3
            | u8::from(self.relaxed) << 4
            | u8::from(self.counts_all) << 5
    }

    /// The place of a one-row text in the slot of its node.
    fn flat_place(&self) -> usize {
        usize::from(self.in_macro) | usize::from(self.exact) << 1
    }

    /// Run a rule. Too many rules in each other use up the layouts of the item.
    pub(crate) fn run(&mut self, id: Id, shape: Shape, rule: Rule<'a>) -> R {
        if self.depth == MOST_RULES {
            self.steps = 0;
            return None;
        }
        self.depth += 1;
        let r = self.with_adopted(id, shape, rule);
        self.depth -= 1;
        r
    }

    /// Is the layout of a node in a shape known, also when it is nothing?
    pub(crate) fn is_known(&self, id: Id, shape: Shape) -> bool {
        let slot = self.tables.slots.get(self.tables.place(id));
        match slot.map(|slot| slot.flat[self.flat_place()]) {
            None | Some(Flat::Unknown) => return false,
            Some(Flat::Yes(_, columns, slack)) if usize::from(columns) + usize::from(slack) <= shape.width => {
                return true;
            }
            Some(_) => {}
        }
        self.flat_mode
            || match self.tables.get(id, shape, self.mode_flags()) {
                Some(Wide::Next(n)) => n > self.allow,
                found => found.is_some(),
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
        if let Some(found) = self.tables.get(id, shape, flags) {
            return found.text();
        }
        let r = self.run(id, shape, rule);
        self.tables.insert(id, shape, flags, Wide::of(r));
        r
    }

    /// The one-row text of a node, its columns and its slack.
    pub(crate) fn flat_of(&mut self, id: Id, rule: Rule<'a>) -> Option<(Text, usize, usize)> {
        let at = self.flat_place();
        match self.tables.slot(id).flat[at] {
            Flat::Yes(t, columns, slack) => {
                let slack = usize::from(slack);
                self.slack = self.slack.max(slack);
                return Some((t, usize::from(columns), slack));
            }
            Flat::No => return None,
            Flat::Unknown => {}
        }
        let outer = core::mem::replace(&mut self.slack, 0);
        let mode = core::mem::replace(&mut self.flat_mode, true);
        // Each mode reads this text.
        let t = self.strictly(|e| e.run(id, Shape::indented(INFINITE, Indent::new(0)), rule));
        self.flat_mode = mode;
        let slack = core::mem::replace(&mut self.slack, outer);
        let columns = t.filter(|t| !self.buf.is_multi(*t)).map(|t| self.buf.width(t));
        if let (Some(t), Some(columns)) = (t, columns)
            && let Ok(columns) = u16::try_from(columns)
            && usize::from(columns) <= self.cfg.max
        {
            // The real rule gives a part the room of a nested row. A wide tab leaves less there than the one row.
            let slack = u8::try_from(slack + self.cfg.tab.saturating_sub(4)).unwrap_or(u8::MAX);
            self.tables.slot(id).flat[at] = Flat::Yes(t, columns, slack);
            self.slack = outer.max(slack.into());
            return Some((t, columns.into(), slack.into()));
        }
        self.tables.slot(id).flat[at] = Flat::No;
        None
    }

    /// The state in front of an item. The tables start again for the nodes of the item.
    pub(crate) fn mark(&mut self, item: Id) -> Mark {
        let first = (self.ast.item_of(item).first, self.tables.slots.len());
        Mark {
            text: self.buf.out.len(),
            clips: self.clips.len(),
            entries: self.tables.entries.len(),
            writes: self.tables.writes,
            outer: core::mem::replace(&mut self.tables.first, first),
        }
    }

    /// Forget the texts of an item. The caller has written its layout.
    pub(crate) fn release(&mut self, mark: Mark) {
        self.buf.out.truncate(mark.text);
        self.clips.truncate(mark.clips);
        self.tables.entries.truncate(mark.entries);
        self.tables.writes = mark.writes;
        self.tables.slots.truncate(self.tables.first.1);
        self.tables.first = mark.outer;
    }
}

#[cfg(test)]
mod tests {
    use super::{Cfg, Engine};
    use crate::{Options, StyleEdition};
    use rsc_syntax::ast::Ast;
    use rsc_syntax::{Edition, parse};

    /// A pass that uses up its budget has no result. A rule that stops early could return a text without some tokens.
    #[test]
    fn a_small_budget_gives_nothing_or_the_complete_text() {
        let source = b"macro_rules! m { ($a:expr) => { f($a, [1, 2], |x| x + 1) }; }
#[derive(Clone)] struct S { a: u8, b: Vec<u8> }
fn f() { let value = first(second, third.fourth().fifth(|x| { match x { A => b, _ => c } }))?; println!(\"{}\", a + b); }";
        let tree = parse(source, Edition::E2021);
        let ast = Ast::new(&tree).expect("tree");
        let format = |steps| {
            let mut engine = Engine::new(&ast, Cfg::new(Options::new(StyleEdition::E2024)), Edition::E2021);
            engine.steps = steps;
            (engine.format_file(), steps.saturating_sub(engine.steps))
        };
        let (complete, used) = format(usize::MAX);
        assert!(complete.is_some());
        for steps in 0..=used {
            assert_eq!(format(steps).0, None, "{steps} of {used}");
        }
        assert_eq!(format(used + 1).0, complete);
    }
}
