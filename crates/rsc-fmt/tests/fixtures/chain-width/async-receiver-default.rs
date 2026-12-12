fn f() {
    let set: JoinSet<_> = std::iter::once(async move { panic!("boom!") }).collect();
}
