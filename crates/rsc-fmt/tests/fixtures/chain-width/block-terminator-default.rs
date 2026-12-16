fn f() {
    server.handle_notification::<language_server::notification::DidChangeWorkspaceFolders, _>({
        let change = read();
        apply(change)
    });
    server
        .handle_notification::<language_server::notification::DidChangeWorkspaceConfiguration, _>(
            {
                let change = read();
                apply(change)
            },
        );
}
