fn update() {
    if checked {
        if ready {
            let selection = Point::new(selection_at_left.start.line, selection_at_left.start.column)
                ..Point::new(selection_at_left.end.line, selection_at_left.end.column);
            let span = Point::new(
                requested_position.start.line,
                requested_position.start.column,
            )
                ..Point::new(requested_position.end.line, requested_position.end.column);
        }
    }
    store(
        display_map
            .snapshot()
            .before(Point::new(row, 0).to_offset(&display_map, Bias::Left))
            ..display_map.snapshot().after(
                Point::new(end_of_current_selection, 0).to_offset(&display_map, Bias::Right),
            ),
    );
    let old = Point::new(
        requested_position.start.line,
        requested_position.start.column,
    )..Point::new(requested_position.end.line, requested_position.end.column);
    let _ = start()..;
    let single = start()..end();
}
