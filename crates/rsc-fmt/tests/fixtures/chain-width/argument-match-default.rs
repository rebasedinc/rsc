fn count() {
    let (open_parens, mut close_parens) =
        sanitized
            .chars()
            .fold((0, 0), |(opens, closes), character| match character {
                '(' => (opens + 1, closes),
                ')' => (opens, closes + 1),
                _ => (opens, closes),
            });
    let (min, max, sum) = self
        .samples
        .iter()
        .fold((u128::MAX, u128::MIN, 0), |(min, max, sum), v| {
            (min.min(v), max.max(v), sum + v)
        });
}
