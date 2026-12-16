//! The first three little-endian u32 fields select the source length, edit start and removal length.
//! The remaining bytes hold the original source followed by the inserted bytes.

use rsc_syntax::{Edition, ParseRevision, SyntaxTree, parse, parse_expression};

pub(crate) fn input(bytes: &[u8]) {
    let Some((header, data)) = bytes.split_first_chunk::<12>() else {
        return;
    };
    let [split, start, remove] = header
        .as_chunks::<4>()
        .0
        .first_chunk::<3>()
        .expect("three fields")
        .map(|v| u32::from_le_bytes(v) as usize);
    let (before, inserted) = data.split_at(split % (data.len() + 1));
    let at = start % (before.len() + 1);
    let end = at + remove % (before.len() - at + 1);
    let after = [&before[..at], inserted, &before[end..]].concat();
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        let check = |original: ParseRevision<'_>, fresh: fn(&[u8], Edition) -> SyntaxTree<'_>| {
            let changed = original.update(&after);
            assert_eq!(changed.tree(), &fresh(&after, edition));
            assert_eq!(changed.update(before).tree(), original.tree());
        };
        check(ParseRevision::new(before, edition), parse);
        check(ParseRevision::expression(before, edition), parse_expression);
    }
}
