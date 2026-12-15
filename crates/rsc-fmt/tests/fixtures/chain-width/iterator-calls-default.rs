fn optional() {
    if enabled {
        if selected {
            Either::Right(Either::Left(std::iter::once(requirement).chain(
                constraints.iter().cloned().map(move |constraint| {
                    let joint = context.and(constraint.marker);
                    update(constraint, joint)
                }),
            )))
        }
    }
}
fn shorter() {
    Either::Right(Either::Left(once(item).chain(items.iter().cloned().map(
        move |entry| {
            let value = lookup(entry);
            render(value)
        },
    ))));
}
