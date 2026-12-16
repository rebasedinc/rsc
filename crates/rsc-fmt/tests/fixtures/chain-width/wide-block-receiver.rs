fn f() {
    let exchange = async {
        let thread = cx
            .update(|cx| {
                connection.clone().new_session(
                    project,
                    PathList::new(&[directory.path()]),
                    cx,
                )
            })
            .await;
        assert!(
            transcript_at_exit.contains("final answer before exit"),
            "final notification should be applied before reporting exit: at exit {transcript_at_exit:?}, after settling {final_transcript:?}"
        );
    }
    .fuse();
    let control = async {
        let thread = cx
            .update(|cx| {
                connection.clone().new_session(
                    project,
                    PathList::new(&[directory.path()]),
                    cx,
                )
            })
            .await;
        assert!(
            transcript_at_exit.contains("final answer before exit"),
            "final notification should be applied before reporting exit: at exit {transcript_at_exit:?}, after settling {final_transcript:?}"
        );
    };
    let wide = match value {
        Some(value) => {
            let   x  =  1;
            call("final notification should be applied before reporting exit: at exit {transcript_at_exit:?}, after settling");
        }
        None => {}
    }
    .fuse();
    let tried = {
        let   y  =  2;
        final_notification_final_notification_final_notification_final_notification_final_notification_x;
    }?;
}
