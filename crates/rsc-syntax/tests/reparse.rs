//! Local grammar boundaries and reader isolation across source revisions.

use rsc_syntax::{Edition, Error, Kind, NodeKind as N, OwnedRevision, ParseError, ParseRevision, parse};

const EDITIONS: [Edition; 4] = [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024];

/// Editing a nested construct must retain its siblings. Replacing the whole file wastes that work.
/// Adding and removing tokens moves both the following declarations and the ends of all enclosing nodes.
#[test]
fn edits_use_the_innermost_safe_entry() {
    let cases = [
        (
            "fn a() { let x = 1; } fn b() {}",
            "fn a() { let x = 200; } fn b() {}",
            N::Literal,
            17..20,
        ),
        (
            "fn a() { let x = 1; } fn b() {}",
            "fn a() { let x = g(2); } fn b() {}",
            N::Statement,
            9..22,
        ),
        (
            "fn a() { x } fn b() {}",
            "fn a() { let x = 2; x } fn b() {}",
            N::Block,
            7..23,
        ),
        (
            "fn a() { m!([x]); } fn b() {}",
            "fn a() { m!([x + 2]); } fn b() {}",
            N::TokenTree,
            12..19,
        ),
        (
            "impl T { fn first() {} fn b() {} }",
            "impl T { fn first(x: i32) {} fn b() {} }",
            N::Item,
            9..28,
        ),
    ];
    for edition in EDITIONS {
        for (old, new, kind, range) in &cases {
            let first = ParseRevision::new(old.as_bytes(), edition);
            let updated = first.update(new.as_bytes());
            assert_eq!(updated.reparsed(), Some((*kind, range.clone())), "{edition:?} {new}");
            assert_eq!(updated.tree(), &parse(new.as_bytes(), edition));
            let unchanged = updated.update(new.as_bytes());
            assert_eq!(unchanged.reparsed(), None);
            let undone = unchanged.update(old.as_bytes());
            assert_eq!(undone.tree(), first.tree());
            assert_eq!(first.tree(), &parse(old.as_bytes(), edition));
        }
    }
}

/// A comment or string can absorb an unchanged closing brace and later items.
/// A false boundary would leave tokens and attributes visible inside the new token.
#[test]
fn an_open_comment_consumes_the_suffix() {
    for edition in EDITIONS {
        let old = b"fn a() { x(); } #[allow(dead_code)] fn b() {}";
        let first = ParseRevision::new(old, edition);
        for prefix in [b"/*".as_slice(), b"fn a() { /*", b"fn a() { r#\""] {
            let start = if prefix.len() == 2 { 0 } else { 9 };
            let bytes = [prefix, &old[start..]].concat();
            let next = first.update(&bytes);
            assert_eq!(next.reparsed(), Some((N::File, 0..bytes.len())));
            assert_eq!(next.tree(), &parse(&bytes, edition));
            if start == 0 {
                let mut tokens = next.tree().root().tokens();
                assert_eq!(
                    tokens.next(),
                    Some((Kind::BlockComment(rsc_syntax::Doc::None), 0..bytes.len()))
                );
                assert_eq!(tokens.next(), None);
                assert_eq!(
                    next.tree().diagnostics()[0].reason,
                    ParseError::Lexical(Error::UnterminatedComment)
                );
            }
            assert_eq!(next.update(old).tree(), first.tree());
        }
    }
}

/// A second edit must use the shifted grammar entries. Stale token indices reparse the wrong block.
/// The nested macro starts a new entry inside a statement that the previous edit just created.
#[test]
fn a_second_edit_uses_the_new_tree() {
    let sources = [
        ("fn a() { x } fn b() { y }", N::File),
        ("fn a() { let x = f(); x } fn b() { y }", N::Block),
        ("fn a() { let x = m!([x]); x } fn b() { y }", N::Statement),
        ("fn a() { let x = m!([x,y]); x } fn b() { y }", N::TokenTree),
        ("fn a() { let x = m!([x,y]); x } fn b() { g(y) }", N::Block),
    ];
    for edition in EDITIONS {
        let mut revision = ParseRevision::new(sources[0].0.as_bytes(), edition);
        for (source, kind) in &sources[1..] {
            revision = revision.update(source.as_bytes());
            assert_eq!(revision.reparsed().unwrap().0, *kind);
            assert_eq!(revision.tree(), &parse(source.as_bytes(), edition));
        }
    }
}

/// A feature diagnostic in a later item must move with its token. It must not force a full parse.
/// The earlier tree still points to the old keyword after both the edit and undo.
#[test]
fn an_unrelated_diagnostic_moves_with_its_item() {
    let source = b"fn f() { 1 } fn g() { reuse Thing::go; }";
    let changed = b"fn f() { 1234 } fn g() { reuse Thing::go; }";
    let first = ParseRevision::new(source, Edition::E2024);
    assert_eq!(first.tree().diagnostics()[0].range, 22..27);
    let next = first.update(changed);
    assert_eq!(next.reparsed(), Some((N::Literal, 9..13)));
    assert_eq!(next.tree().diagnostics()[0].range, 25..30);
    assert_eq!(next.tree(), &parse(changed, Edition::E2024));
    assert_eq!(next.update(source).tree(), first.tree());
}

/// Restarting inside a macro must keep the enclosing depth. Resetting the depth accepts excessive nesting.
/// Whole-file recovery must keep the later item in the same error range as a clean parse.
#[test]
fn a_nested_edit_cannot_reset_the_depth_budget() {
    let original = b"fn f() { m!([x]); } fn next() {}";
    let changed = format!(
        "fn f() {{ m!([{}x{}]); }} fn next() {{}}",
        "(".repeat(251),
        ")".repeat(251)
    );
    let first = ParseRevision::new(original, Edition::E2024);
    let next = first.update(changed.as_bytes());
    assert_eq!(next.tree(), &parse(changed.as_bytes(), Edition::E2024));
    assert_eq!(next.tree().diagnostics()[0].reason, ParseError::DepthLimit);
    assert_eq!(next.reparsed(), Some((N::File, 0..changed.len())));
}

/// A broken later item must not invalidate a complete earlier statement.
/// Its recovery nodes and diagnostics must keep their positions after the replacement changes the token count.
#[test]
fn a_later_incomplete_item_keeps_its_diagnostics() {
    let old = b"fn a() { let x = 1; } fn b(";
    let new = b"fn a() { let x = g(2); } fn b(";
    let original = ParseRevision::new(old, Edition::E2024);
    let changed = original.update(new);
    assert_eq!(changed.reparsed(), Some((N::Statement, 9..22)));
    assert_eq!(changed.tree(), &parse(new, Edition::E2024));
    assert_eq!(changed.tree().diagnostics()[0].range, new.len()..new.len());
    assert_eq!(changed.update(old).tree(), original.tree());
}

/// An equal buffer and a same-width literal edit keep every syntax range.
/// Copying the tables for each reader duplicates the same diagnostics.
#[test]
fn readers_share_unchanged_tables_but_read_their_own_bytes() {
    let source = b"fn f() { 1 } fn g() { reuse Thing::go; }";
    let first = ParseRevision::new(source, Edition::E2024);
    let copy = source.to_vec();
    let equal = first.update(&copy);
    assert!(core::ptr::eq(equal.tree().source(), copy.as_slice()));
    assert_eq!(equal.reparsed(), None);
    let changed = equal.update(b"fn f() { 2 } fn g() { reuse Thing::go; }");
    assert_eq!(changed.reparsed(), Some((N::Literal, 9..10)));
    let diagnostics = first.tree().diagnostics();
    assert_eq!(diagnostics[0].range, 22..27);
    for revision in [&equal, &changed] {
        assert!(core::ptr::eq(diagnostics, revision.tree().diagnostics()));
        assert!(!first.tree().root().belongs_to(revision.tree()));
    }
    assert_eq!(first.tree().source()[9], b'1');
    assert_eq!(changed.tree().source()[9], b'2');
}

/// An editor can release or repair a draft while an agent still reads its old bytes.
/// Copying the source wastes memory. Overwriting it changes the spelling of an earlier literal.
#[test]
fn owned_readers_keep_the_original_allocation_across_edits_and_repair() {
    let original = b"fn f() { 1 }";
    let edited = b"fn f() { 2 }";
    let broken = b"fn f() { \xff }";
    for edition in EDITIONS {
        let mut bytes = Vec::with_capacity(64);
        bytes.extend_from_slice(original);
        let allocation = bytes.as_ptr();
        let first = OwnedRevision::new(bytes, edition);
        let reader = first.clone();
        let same = first.update(original.to_vec());
        let next = edited.to_vec();
        let capacity = next.capacity();
        let changed = same.update(next);
        let invalid = changed.update(broken.to_vec());
        let repaired = invalid.update(original.to_vec());
        let base = OwnedRevision::buffer_bytes([&first]);
        assert!(base > 64);
        assert_eq!(
            OwnedRevision::buffer_bytes([&reader, &first, &same, &changed]),
            base + capacity
        );
        drop(first);
        let tree = reader.tree();
        let borrowed = reader.as_file().expect("an item file");
        assert_eq!(borrowed.tree().source().as_ptr(), allocation);
        let temporary = borrowed.update(edited);
        assert_eq!(temporary.reparsed(), Some((N::Literal, 9..10)));
        assert_eq!(temporary.tree(), &changed.tree());
        assert_eq!(tree.source().as_ptr(), allocation);
        assert_eq!(same.tree().source().as_ptr(), allocation);
        assert_eq!(same.reparsed(), None);
        assert_eq!(changed.reparsed(), Some((N::Literal, 9..10)));
        assert!(!tree.root().belongs_to(&changed.tree()));
        assert_eq!(changed.tree(), parse(edited, edition));
        assert_eq!(invalid.tree(), parse(broken, edition));
        assert_eq!(invalid.tree().diagnostics()[0].range, 9..10);
        assert_eq!(repaired.tree(), parse(original, edition));
        assert_eq!(tree, repaired.tree());
        assert!(!tree.root().belongs_to(&repaired.tree()));
    }
}

fn update_sharing_tables(first: &OwnedRevision, source: &[u8]) -> OwnedRevision {
    let bytes = source.to_vec();
    let capacity = bytes.capacity();
    let before = OwnedRevision::buffer_bytes([first]);
    let next = first.update(bytes);
    assert_eq!(OwnedRevision::buffer_bytes([first, &next]), before + capacity);
    next
}

/// Renaming a local with the same width leaves the token and node tables unchanged.
/// Rebuilding all tables duplicates the rest of the file on each keystroke.
#[test]
fn a_rename_reuses_unchanged_records() {
    let first = OwnedRevision::new(b"fn f() { let key = 1; } fn g() {}".to_vec(), Edition::E2024);
    let next = update_sharing_tables(&first, b"fn f() { let val = 1; } fn g() {}");
    assert_eq!(next.reparsed(), Some((N::Statement, 9..21)));
    assert_eq!(next.tree(), parse(b"fn f() { let val = 1; } fn g() {}", Edition::E2024));
}

/// A longer final statement moves no later grammar entry. Copying its restart table duplicates every earlier entry.
#[test]
fn the_last_statement_shares_unchanged_restart_points() {
    let first = OwnedRevision::new(b"fn a() {} fn f() { let x = 1; }".to_vec(), Edition::E2024);
    let source = b"fn a() {} fn f() { let x = g(2); }";
    let next = first.update(source.to_vec());
    assert_eq!(next.tree(), parse(source, Edition::E2024));
    // Only the restart points can share storage. The source, tokens and nodes changed. Both parses have no errors.
    let separate = OwnedRevision::buffer_bytes([&first]) + OwnedRevision::buffer_bytes([&next]);
    assert!(OwnedRevision::buffer_bytes([&first, &next]) < separate);
}

/// An included expression stays an expression after an edit, a complete reparse and a repair.
/// Dropping the entry on fallback accepts an item and rejects the repaired literal.
/// A longer final literal changes no token start. Copying a table charges the same records twice.
#[test]
fn included_expressions_keep_their_grammar_through_recovery() {
    for edition in EDITIONS {
        let original = OwnedRevision::expression(b"42".to_vec(), edition);
        assert_eq!(original.tree().diagnostics(), []);
        let broken = original.update(b"fn f() {}".to_vec());
        assert_eq!(
            broken.tree().diagnostics()[0].reason,
            ParseError::Expected("expression")
        );
        assert_eq!(broken.tree().diagnostics()[0].range, 0..2);
        let repaired = broken.update(b"42".to_vec());
        assert_eq!(repaired.tree(), original.tree());
        let edited = update_sharing_tables(&repaired, b"420");
        assert_eq!(edited.reparsed(), Some((N::Literal, 0..3)));
        assert_eq!(edited.tree().source(), b"420");
        assert_eq!(original.tree().source(), b"42");
    }
}

/// An earlier error can force a complete parse after a rename in a later item.
/// Keeping a second copy of equal syntax and diagnostics wastes the reader's memory budget.
#[test]
fn a_rename_after_an_error_shares_unchanged_records() {
    let old = b"fn broken() { let x = ; } fn f() { let key = 1; }";
    let new = b"fn broken() { let x = ; } fn f() { let val = 1; }";
    let first = OwnedRevision::new(old.to_vec(), Edition::E2024);
    let next = update_sharing_tables(&first, new);
    let tree = next.tree();
    assert_eq!(tree.source(), new);
    assert_eq!(tree.diagnostics().len(), 1);
    assert_eq!(tree.diagnostics()[0].reason, ParseError::Expected("expression"));
    assert_eq!(tree.diagnostics()[0].range, 22..23);
}
