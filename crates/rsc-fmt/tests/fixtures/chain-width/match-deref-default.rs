fn f() {
    let selected_render_pipeline_query_set =
        match contents.map(|v| v.try_into::<SelectedPipelineForTheCurrentViewModel>(&mut *store)) {
            None => fallback,
            Some(v) => v,
        };
}
