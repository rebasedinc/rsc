fn check() {
    push(
        item.missing().ok_or_else(|| {
            log();
            fail()
        })?,
        next,
    );
    a.b()
        .method(if ready { Color::Accent } else { Color::Muted })
        .done();
    Some(
        item.color(if is_current {
            Color::Accent
        } else {
            Color::Muted
        })
        .size(Small),
    );
}
