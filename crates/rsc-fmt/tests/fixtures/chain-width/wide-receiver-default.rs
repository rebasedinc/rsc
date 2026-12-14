fn limit() {
    let end =
        (snapshot.point_to_offset(Point::new(range.end.row + 1, 0)) + 1usize).min(snapshot.len());
    let start = (initial + 1).min(snapshot.len());
}
