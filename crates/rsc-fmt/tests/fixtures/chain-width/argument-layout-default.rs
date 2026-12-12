fn check() {
    let result = Some(Value::new(
        a,
        #[cfg(feature = "metrics")]
        stats.clone(),
    ));
    let entries = [
        one,
        #[cfg(unix)]
        two,
        three,
    ];
    values
        .iter()
        .map(
            #[cfg(unix)]
            f,
        )
        .collect();
    let date = Date::new(
        #[allow(deprecated)]
        NaiveDateTime::from_timestamp_opt(9600, 0).expect("Invalid NaiveDateTime for date"),
    );
    let new_points: HashMap<String, Vec<Point>> =
        if let Some(anchors) = self.buffer_marks.get(&buffer.read(cx).remote_id()) {
            anchors
                .iter()
                .map(|(name, anchors)| {
                    (
                        name.clone(),
                        buffer
                            .read(cx)
                            .summaries_for_anchors::<Point, _>(anchors.iter().copied())
                            .collect(),
                    )
                })
                .collect()
        } else {
            HashMap::default()
        };
}
