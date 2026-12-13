fn start() {
    b.try_set(async move { 20 })
        .unwrap_or_else(|_| panic!("incorrect size"));
    let result = Builder::new()
        .name("name")
        .spawn(async { "task executed" })
        .unwrap()
        .await;
    cqe.result
        .map(|fd| unsafe { crate::fs::File::from_raw_fd(fd as i32) })
}
fn register() {
    if ready {
        let Some(value) = env.open_database::<SerdeBincode<PromptIdV1>, SerdeBincode<String>>(
            &txn,
            Some("bodies"),
        )?
        else {
            return;
        };
        let Some(bodies_v1_db) = env
            .open_database::<SerdeBincode<PromptIdV1>, SerdeBincode<String>>(
                &txn,
                Some("bodies"),
            )?
        else {
            return;
        };
        this.future.set(MaybeDangling::new(unsafe {
            Self::new_future(this.cancellation_token)
        }));
    }
}
fn select() {
    self.go(async {
        get(previously_buffered_bytes_in_the_input_stream_before_the_current_message)
    })
    .await;
    self.go(async { get(previously_buffered_bytes_in_the_input_stream_before_the_current_message) })
        .await
}
fn send_request() {
    send(a, async {
        read();
    });
    send(
        async {
            read();
        },
        a,
    );
    send(
        const {
            read();
        },
    );
    Ok(ctx.get().hooks.send(
        a,
        Box::new(async {
            read();
        }),
    ));
}
fn comments() {
    send(
        a,
        Box::new(async {
            // pending
        }),
    );
    send({ /* empty */ }, a);
    send(
        a,
        Box::new(async { // pending
        }),
    );
}
