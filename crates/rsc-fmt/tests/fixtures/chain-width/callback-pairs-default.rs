fn launch() {
    let (runnable, task) = pool
        .new_task()
        .metadata(RunnableMeta {
            location,
            start: now(),
        })
        .spawn(
            move |_| async move {
                let _ = tx.send(());
            },
            move |runnable| {
                dispatcher.dispatch_after(duration, runnable);
            },
        );
    wrap.spawn(move |_| async move { ready() }, |id| id);
}
fn planes() {
    if active {
        interleave_planes_inner::<PLANES, N>(
            out.as_chunks_mut::<N>().0,
            <[_; PLANES]>::try_from(planes)
                .unwrap()
                .map(|arr| arr.as_chunks::<N>().0),
        )
    }
}
