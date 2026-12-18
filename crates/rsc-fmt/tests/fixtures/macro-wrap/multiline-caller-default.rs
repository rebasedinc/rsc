#[check]
async fn help() {
    client
        .execute(Command::new(
            vec!["stream", "create", "--help"],
            format!(
                r#"Create a stream

Usage: stream create [OPTIONS] <NAME>
"#,
            ),
        ))
        .await;
    client
        .execute(Command::new(vec!["status"], format!("status")))
        .await;
}
