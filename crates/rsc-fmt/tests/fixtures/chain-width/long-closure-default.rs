fn f() {
    let find = |a| {
        collector
            .query()
            .filter(|q| q.id == a)
            .map(|x| x.to_string())
            .collect()
    };
}
