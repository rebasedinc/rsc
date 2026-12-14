fn update() {
    cx.set_shared_state(indoc! {"
    first
    second
"})
        .await;
    cx.shared_state()
        .await
        .assert_eq(indoc! {r"func (a stringˇ) {
    check(a)
}"});
}
