fn dispatch() {
    if active {
        if active {
            if active {
                if active {
                    workspace.show_notification(
                        NotificationId::unique::<CliInstallFailed>(),
                        cx,
                        |cx| {
                            cx.new(|cx| {
                                MessageNotification::new("Complete installation from the menu.", cx)
                                    .with_title("Installation failed")
                                    .details("Show me how")
                                    .url(DOCS_URL)
                            })
                        },
                    );
                }
            }
        }
    }
}
fn send() {
    if active {
        if active {
            if active {
                if active {
                    workspace.show_notification(NotificationId::unique::<Deferred>(), cx, |cx| {
                        cx.new(|cx| {
                            MessageNotification::new("Complete installation from the menu.", cx)
                                .with_title("Installation failed")
                                .details("Show me how")
                                .url(DOCS_URL)
                        })
                    });
                }
            }
        }
    }
}
