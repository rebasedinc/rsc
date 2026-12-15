#[observer]
async fn check() {
    fs.insert_tree(
        path!("/root"),
        json!({
            "main.rs": "fn main() {}",
        }),
    )
    .await;
    assert!(
        project
            .read(cx)
            .get_open_buffer(&definitions[0].path, cx)
            .is_none()
    );
    assert!(
        first
            .read(cx)
            .get_open_buffer(&definitions[1].path, cx)
            .is_none()
    );
}
