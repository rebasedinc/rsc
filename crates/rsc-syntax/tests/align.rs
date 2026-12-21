//! The alignment of the significant tokens of two revisions, which maps an editor position of unsaved bytes to its saved
//! bytes and back.

use rsc_syntax::{Alignment, Change, Edition, parse};

fn align(old: &str, new: &str, limit: usize) -> Option<Alignment> {
    Alignment::new(
        &parse(old.as_bytes(), Edition::E2024),
        &parse(new.as_bytes(), Edition::E2024),
        limit,
    )
}

/// Contract: each region of changed significant tokens has its exact bytes in both revisions, and a byte of an unchanged
/// token maps to the same place of the other revision. Whitespace and plain comments change no region, and a
/// documentation comment does. Catches a stale place after a whitespace edit, two edits that merge into one region, an
/// insertion with no place in the old revision, a position next to a changed token that maps to the old token there,
/// and a changed documentation comment that hides its edit.
/// Oracle: byte offsets counted by hand in each source.
#[test]
fn regions_and_places_follow_the_changed_tokens() {
    // Only whitespace and a plain comment change. `x` is at 9..10 in the old source and at 22..23 in the new one.
    let moved = align("fn a() { x }\n", "// note\nfn  a() {\n    x\n}\n", 0).unwrap();
    assert_eq!(moved.changes(), &[]);
    assert_eq!((moved.old_byte(22), moved.old_byte(23)), (Some(9), Some(10)));
    assert_eq!(moved.new_range(9..10), Some(22..23));
    assert_eq!(moved.old_byte(19), None);

    // Two edits in two bodies: `1` becomes `10`, and `+ 3` follows `2`, which ends at byte 23 of the old source.
    // The limit holds the four removed and added tokens `1`, `10`, `+` and `3`.
    let two = align("fn a() { 1 } fn b() { 2 }", "fn a() { 10 } fn b() { 2 + 3 }", 4).unwrap();
    let expected = [
        Change { old: 9..10, new: 9..11 },
        Change {
            old: 23..23,
            new: 25..28,
        },
    ];
    assert_eq!(two.changes(), &expected);
    assert_eq!(two.old_byte(17), Some(16));
    assert_eq!(two.old_byte(24), Some(23));
    assert_eq!((two.old_byte(9), two.old_byte(25)), (None, None));
    assert_eq!(two.new_range(16..17), Some(17..18));
    assert_eq!(two.new_range(9..10), None);

    // The cursor between `(` and a changed argument touches the changed token, so it maps to nothing.
    let call = align("f(x)", "f(y)", 2).unwrap();
    assert_eq!((call.old_byte(1), call.old_byte(2)), (Some(1), None));

    // A new item after the last one: the old side is empty at the end of `}`.
    let added = align("fn a() {}", "fn a() {} fn b() {} fn c() {}", 0).unwrap();
    assert_eq!(added.changes(), &[Change { old: 9..9, new: 10..29 }]);

    // The text of a documentation comment is significant.
    let doc = align("/// one\nfn a() {}", "/// two\nfn a() {}", 2).unwrap();
    assert_eq!(doc.changes(), &[Change { old: 0..7, new: 0..7 }]);
    assert_eq!(doc.old_byte(11), Some(11));
}

/// Contract: an alignment that needs more removed and added tokens than the limit is refused, unless one side of the
/// changed region is empty. Catches a search that ignores its bound.
/// Oracle: four removed and four added identifiers, counted by hand.
#[test]
fn the_limit_bounds_the_changed_tokens() {
    assert!(align("a b c d", "e f g h", 7).is_none());
    let all = align("a b c d", "e f g h", 8).unwrap();
    assert_eq!(all.changes(), &[Change { old: 0..7, new: 0..7 }]);
}

/// Contract: the alignment removes and adds the fewest tokens, and each unchanged token of the new revision maps to an
/// equal token of the old one. Catches a walk back that leaves the found path, a lost equal run, and a region that
/// covers an unchanged token.
/// Oracle: the length of the longest common subsequence from the dynamic program over all prefixes, which shares no
/// code with the search.
#[test]
fn the_alignment_is_shortest_and_maps_equal_tokens() {
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = move |bound: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from((seed >> 33) % u64::try_from(bound).unwrap()).unwrap()
    };
    for _ in 0..2_000 {
        let mut words = || -> Vec<&'static str> { (0..next(13)).map(|_| ["a", "b", "c"][next(3)]).collect() };
        let (a, b) = (words(), words());
        let (old, new) = (a.join(" "), b.join(" "));
        let alignment = align(&old, &new, a.len() + b.len()).unwrap();
        let mut table = vec![vec![0_usize; b.len() + 1]; a.len() + 1];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                table[i][j] = if a[i] == b[j] {
                    table[i + 1][j + 1] + 1
                } else {
                    table[i + 1][j].max(table[i][j + 1])
                };
            }
        }
        let count = |text: &str, range: std::ops::Range<usize>| text.get(range).unwrap().split_whitespace().count();
        let removed: usize = alignment
            .changes()
            .iter()
            .map(|change| count(&old, change.old.clone()))
            .sum();
        let added: usize = alignment
            .changes()
            .iter()
            .map(|change| count(&new, change.new.clone()))
            .sum();
        assert_eq!(
            (removed, added),
            (a.len() - table[0][0], b.len() - table[0][0]),
            "{old:?} -> {new:?}"
        );
        // Each word is one byte, so its start is twice its index.
        for (index, word) in b.iter().enumerate() {
            let changed = alignment
                .changes()
                .iter()
                .any(|change| change.new.contains(&(2 * index)));
            match alignment.old_byte(2 * index) {
                Some(at) => assert!(!changed && a[at / 2] == *word, "{old:?} -> {new:?} at {index}"),
                None => assert!(changed, "{old:?} -> {new:?} at {index}"),
            }
        }
    }
}
