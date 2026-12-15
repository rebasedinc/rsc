fn replace() {
    if enabled {
        {
            prompt_inputs.related_files.as_mut().unwrap()[0].excerpts =
                vec![zeta_prompt::RelatedExcerpt {
                    row_range: 40..42,
                    text: std::sync::Arc::from("// unrelated\n// fragment\n"),
                    order: 0,
                    context_source: zeta_prompt::ContextSource::Bm25,
                }];
            short = vec![zeta_prompt::RelatedExcerpt {
                row_range: 40..42,
                text: std::sync::Arc::from("// unrelated\n// fragment\n"),
                order: 0,
                context_source: zeta_prompt::ContextSource::Bm25,
            }];
        }
    }
}
