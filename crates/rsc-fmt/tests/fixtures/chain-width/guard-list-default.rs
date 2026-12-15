fn f0() {
    if guard {
        if guard {
            if guard {
                if guard {
                    if guard {
                        if guard {
                            let curve_evaluator = evaluation_state
                                .evaluators
                                .get_or_insert_with(curve_evaluator_id.clone(), || {
                                    curve.0.create_evaluator()
                                });
                        }
                    }
                }
            }
        }
    }
}
fn f1() {
    let complete_from_position = cx.to_lsp(MultiBufferOffset(
        marked_ranges.remove(&complete_from_marker).unwrap()[0].start,
    ));
}
fn f2() {
    if guard {
        if guard {
            if guard {
                if guard {
                    let all_selections = editor.update(cx, |editor, cx| {
                        editor
                            .selections
                            .display_ranges(&editor.display_snapshot(cx))
                    });
                }
            }
        }
    }
}
