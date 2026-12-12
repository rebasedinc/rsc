fn f() {
    call(
        4 + self
            .records
            .as_ref()
            .iter()
            .map(|v| v.serialized_size())
            .sum::<usize>(),
    );
    let len = item.len()
        + self
            .records
            .as_ref()
            .iter()
            .map(|v| v.serialized_size())
            .sum::<usize>();
}
