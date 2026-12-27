//! Checks that every source byte has exactly one leaf owner after recovery.

use rsc_syntax::ast::Ast;
use rsc_syntax::{Edition, Element, parse};

pub(crate) fn input(source: &[u8]) {
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        let closed = parse(source, edition);
        // Any three tokens can be the range of an argument.
        let tokens: Vec<_> = closed.root().tokens().map(|(_, range)| range).collect();
        let ranges = tokens.iter().zip(tokens.iter().skip(2)).map(|(a, b)| a.start..b.end);
        let open = parse(source, edition).open(|_| true, &ranges.collect::<Vec<_>>());
        for tree in [closed, rsc_syntax::parse_expression(source, edition), open] {
            assert_eq!(tree.root().range(), 0..source.len());
            let mut stack = vec![tree.root().children()];
            let mut offset = 0;
            while let Some(children) = stack.last_mut() {
                match children.next() {
                    Some(Element::Node(node)) => {
                        // Each token of a macro expression must own the same bytes.
                        if let Some(expr) = node.parse_expression() {
                            assert!(expr.root().tokens().eq(node.tokens()));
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
            // The typed tree reads each syntax tree, also with errors.
            for n in Ast::new(&tree).iter().flat_map(|ast| &ast.nodes) {
                assert!(n.lo <= n.hi && n.hi as usize <= source.len(), "{n:?}");
            }
            for diag in tree.diagnostics() {
                assert!(diag.range.start <= diag.range.end && diag.range.end <= source.len());
            }
        }
    }
}
