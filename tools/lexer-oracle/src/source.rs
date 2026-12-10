//! Maps the compiler's UTF-8 input back to the original byte coordinates.

use std::borrow::Cow;

pub(super) struct Source<'a> {
    pub text: Cow<'a, str>,
    pub bom: usize,
    changes: Vec<(usize, usize)>,
}

impl<'a> Source<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        let content = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let bom = bytes.len() - content.len();
        if let Ok(text) = std::str::from_utf8(content)
            && !text.contains("\r\n")
        {
            return Self {
                text: Cow::Borrowed(text),
                bom,
                changes: Vec::new(),
            };
        }
        let mut text = String::with_capacity(content.len());
        let mut offset = bom;
        let mut changes = Vec::new();
        for chunk in content.utf8_chunks() {
            let mut chars = chunk.valid().chars().peekable();
            while let Some(ch) = chars.next() {
                if ch == '\r' && chars.next_if_eq(&'\n').is_some() {
                    text.push('\n');
                    offset += 2;
                    changes.push((text.len(), offset));
                } else {
                    text.push(ch);
                    offset += ch.len_utf8();
                }
            }
            if !chunk.invalid().is_empty() {
                text.push('\u{fffd}');
                offset += chunk.invalid().len();
                changes.push((text.len(), offset));
            }
        }
        Self {
            text: Cow::Owned(text),
            bom,
            changes,
        }
    }

    pub fn physical(&self, pos: usize) -> usize {
        let end = self.changes.partition_point(|&(logical, _)| logical <= pos);
        let (logical, physical) = self
            .changes
            .get(..end)
            .and_then(|s| s.last())
            .copied()
            .unwrap_or((0, self.bom));
        physical + (pos - logical)
    }
}
