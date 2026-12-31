//! The space that a rule can use.

use alloc::vec::Vec;

/// The indentation of a row: whole blocks, then extra columns.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct Indent {
    pub(crate) block: usize,
    pub(crate) align: usize,
}

impl Indent {
    pub(crate) fn new(block: usize) -> Self {
        Self { block, align: 0 }
    }

    /// `from_width`: the indentation with these columns. `hard` is the size of a tab character. Then the columns behind
    /// the last whole block are extra columns.
    pub(crate) fn of(columns: usize, hard: Option<usize>) -> Self {
        let align = hard.map_or(0, |tab| columns % tab);
        Self {
            block: columns - align,
            align,
        }
    }

    pub(crate) fn width(self) -> usize {
        self.block + self.align
    }

    /// The blocks without the extra columns.
    pub(crate) fn block_only(self) -> Self {
        Self::new(self.block)
    }

    /// One more block of `tab` columns.
    pub(crate) fn deeper(self, tab: usize) -> Self {
        Self {
            block: self.block + tab,
            align: self.align,
        }
    }

    /// One block of `tab` columns less.
    pub(crate) fn shallower(self, tab: usize) -> Self {
        Self {
            block: self.block.saturating_sub(tab),
            align: self.align,
        }
    }

    /// Write the indentation of a row. `hard` is the size of a tab character. Then each block is a tab.
    pub(crate) fn push(self, out: &mut Vec<u8>, hard: Option<usize>) {
        let tabs = hard.map_or(0, |tab| self.block / tab);
        out.resize(out.len() + tabs, b'\t');
        let spaces = if hard.is_some() { self.align } else { self.width() };
        out.resize(out.len() + spaces, b' ');
    }

    pub(crate) fn plus(self, n: usize) -> Self {
        Self {
            block: self.block,
            align: self.align + n,
        }
    }
}

/// The columns that are free, the indentation of the next row and the column of the text on this row.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct Shape {
    pub(crate) width: usize,
    pub(crate) indent: Indent,
    /// The columns between the block indentation and the text.
    pub(crate) offset: usize,
}

/// The width of a row without a limit.
pub(crate) const INFINITE: usize = 8096;

impl Shape {
    pub(crate) fn legacy(width: usize, indent: Indent) -> Self {
        Self {
            width,
            indent,
            offset: indent.align,
        }
    }

    pub(crate) fn indented(max: usize, indent: Indent) -> Self {
        Self {
            width: max.saturating_sub(indent.width()),
            indent,
            offset: indent.align,
        }
    }

    pub(crate) fn with_max_width(self, max: usize) -> Self {
        Self {
            width: max.saturating_sub(self.indent.width()),
            ..self
        }
    }

    /// The same space with rows that end at the column `end` at the latest.
    pub(crate) fn until(self, end: usize) -> Self {
        Self {
            width: self.width.min(end.saturating_sub(self.indent.width())),
            ..self
        }
    }

    pub(crate) fn visual_indent(self, n: usize) -> Self {
        let align = self.offset + n;
        Self {
            width: self.width,
            indent: Indent {
                block: self.indent.block,
                align,
            },
            offset: align,
        }
    }

    pub(crate) fn block_indent(self, n: usize) -> Self {
        if self.indent.align == 0 {
            Self {
                width: self.width,
                indent: Indent::new(self.indent.block + n),
                offset: 0,
            }
        } else {
            Self {
                width: self.width,
                indent: self.indent.plus(n),
                offset: self.indent.align + n,
            }
        }
    }

    pub(crate) fn block_left(self, n: usize) -> Option<Self> {
        self.block_indent(n).sub_width(n)
    }

    /// The same space with rows at the block indentation.
    pub(crate) fn block(self) -> Self {
        Self {
            indent: self.indent.block_only(),
            ..self
        }
    }

    pub(crate) fn sub_width(self, n: usize) -> Option<Self> {
        Some(Self {
            width: self.width.checked_sub(n)?,
            ..self
        })
    }

    pub(crate) fn saturating_sub_width(self, n: usize) -> Self {
        Self {
            width: self.width.saturating_sub(n),
            ..self
        }
    }

    pub(crate) fn shrink_left(self, n: usize) -> Option<Self> {
        Some(Self {
            width: self.width.checked_sub(n)?,
            indent: self.indent.plus(n),
            offset: self.offset + n,
        })
    }

    pub(crate) fn offset_left(self, n: usize) -> Option<Self> {
        Some(Self {
            width: self.width.checked_sub(n)?,
            offset: self.offset + n,
            ..self
        })
    }

    pub(crate) fn used_width(self) -> usize {
        self.indent.block + self.offset
    }

    /// The indentation of a row that starts where the text starts.
    pub(crate) fn start(self) -> Indent {
        Indent {
            block: self.indent.block,
            align: self.offset,
        }
    }

    pub(crate) fn rhs_overhead(self, max: usize) -> usize {
        max.saturating_sub(self.used_width() + self.width)
    }
}
