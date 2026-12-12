fn f() {
    4 + self.request.encoded_size()
        + 4
        + self
            .records
            .as_ref()
            .iter()
            .map(|v| v.serialized_size())
            .sum::<usize>()
}
