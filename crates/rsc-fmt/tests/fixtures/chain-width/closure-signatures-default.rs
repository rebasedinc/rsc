fn compare_ranges() {
    cx.update(|inner| {
        let compare = |buffer: &BufferSnapshot,
                       a: &ExcerptRange<text::Anchor>,
                       b: &ExcerptRange<text::Anchor>| {
            trace(buffer);
            order(a, b)
        };
        apply(compare);
    });
}
fn schedule() {
    call({
        prepare();
        move |caller: Caller<'_, State>,
              a: Option<Rooted<External>>,
              b: Option<Rooted<External>>,
              c: Option<Rooted<External>>| {
            record(a, b, c);
            finish(caller)
        }
    });
    cx.update(|app| {
        let tick =
            move |app: &mut App, _wait: Option<Duration>| -> Result<Option<Duration>, AppExit> {
                app.process();
                Ok(None)
            };
        install(tick);
    });
}
