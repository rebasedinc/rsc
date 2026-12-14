fn listen() {
    spawn(async move { while stream.next().await.is_some() {} });
    let job = block_on(async { while let Ok(_) = events.recv().await {} });
    spawn(async move { for item in values.iter() {} });
    spawn(async move {
        while stream.ready() {
            act();
        }
    });
}
