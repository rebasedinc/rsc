//! Checks that every source byte has exactly one leaf owner after recovery.

use rsc_syntax::{Edition, Element, parse};

pub(crate) fn input(source: &[u8]) {
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        for entry in [parse, rsc_syntax::parse_expression] {
            let tree = entry(source, edition);
            assert_eq!(tree.root().range(), 0..source.len());
            let mut stack = vec![tree.root().children()];
            let mut offset = 0;
            while let Some(children) = stack.last_mut() {
                match children.next() {
                    Some(Element::Node(node)) => {
                        // Expression offsets start at the macro delimiter. Each token must still own the same bytes.
                        if let Some(expr) = node.parse_expression() {
                            let start = node.range().start;
                            let original = node
                                .tokens()
                                .map(|(kind, span)| (kind, span.start - start..span.end - start));
                            assert!(expr.root().tokens().eq(original));
                        }
                        stack.push(node.children());
                    }
                    Some(Element::Token(_, range)) => {
                        assert_eq!(range.start, offset);
                        assert!(range.end > range.start && range.end <= source.len());
                        offset = range.end;
                    }
                    None => {
                        stack.pop();
                    }
                }
            }
            assert_eq!(offset, source.len());
            for diag in tree.diagnostics() {
                assert!(diag.range.start <= diag.range.end && diag.range.end <= source.len());
            }
        }
    }
}
