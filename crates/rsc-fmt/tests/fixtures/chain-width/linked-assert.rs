fn checks() {
    assert!(
        project
            .update(cx, |state, cx| {
                let id = state.selected(cx).id();

                state.remove(id, cx)
            })
            .await
            .is_ok()
    );
    assert!(
        db.transaction(|tx| async move {
            let id = tx.reserve().await?;
            tx.fetch(id).await
        })
        .await
        .is_err()
    );
    assert!(
        encoder
            .update_config(
                Options {
                    field: Some(value),
                    ..Options::default()
                },
                &mut context,
            )
            .is_ok()
    );
    assert!(
        buffer
            .read_with(cx, |buffer, _| buffer.is_empty())
            .unwrap()
    );
}
