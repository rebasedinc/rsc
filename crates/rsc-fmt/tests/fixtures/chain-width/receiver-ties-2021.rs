fn compare() {
    let max_diff =
        a.0.iter()
            .zip(b.0.iter())
            .fold(0.0, |diff, (&a, &b)| f32::max(diff, (a - b).abs()));
    let max_val =
        a.0.iter()
            .chain(b.0.iter())
            .fold(0.0, |maxv, &a| f32::max(maxv, a));
    let long_maximum = long
        .0
        .iter()
        .chain(other.0.iter())
        .fold(0.0, |maxv, &a| f32::max(maxv, a));
    let value = a.0.foo().bar();
    let part =
        a.0 .1
            .iter()
            .map(|v| v.to_string())
            .filter_map(|v| v.parse().ok())
            .collect();
    let result =
        xx.x.iter()
            .map(|v| v.to_string())
            .filter_map(|v| v.parse().ok())
            .collect();
    let mut matches = self
        .syntax
        .matches(range, &self.text, |grammar| grammar.error_query.as_ref());
    let mut new_ranges = self
        .excerpts
        .iter()
        .filter(|excerpt| excerpt.range.start.buffer_id == buffer_id)
        .map(|excerpt| {
            let snapshot = excerpt.buffer.read(cx).snapshot();
            let r = excerpt.range.to_point(&snapshot);
            r
        })
        .collect();
}
