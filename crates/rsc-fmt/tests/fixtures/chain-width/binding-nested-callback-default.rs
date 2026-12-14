fn filter() {
    if ready {
        if active {
            let fmt_layer =
                fmt_layer.with_filter(tracing_subscriber::filter::FilterFn::new(|meta| {
                    meta.fields().field("tracy.frame_mark").is_none()
                }));
            let layer = layer.with_filter(Filter::new(|meta| meta.is_empty()));
        }
    }
}
