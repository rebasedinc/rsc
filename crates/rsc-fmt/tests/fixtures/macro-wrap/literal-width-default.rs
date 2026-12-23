fn f() {
    let payload = format!(
        r#"{{"timestamp": "2000-01-{:02}T{:02}:{:02}:{:02}Z", "level": "info", "command": "command-{}"}}"#,
        day, hour, minute, second, i
    );
    let command = format!(
        r#"
RUN --mount=type=bind,from=dev_containers_feature_content_source,source=./{id},target=/tmp/build-features-src/{id} \
&& rm -rf {dest}/{id}
"#,
    );
    report!(
        b"Cannot send the request because the server closed the connection before the client sent the header.",
        id
    );
    report!(
        c"Cannot send the request because the server closed the connection before the client sent the header.",
        id
    );
    report!(
        "Cannot send the request because the server closed the connection before the client sent the header.",
        id
    );
}
