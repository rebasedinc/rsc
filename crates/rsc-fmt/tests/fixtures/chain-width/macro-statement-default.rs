async fn run() {
    executor.spawn(async move {
        loop {
            select! { next => tick() }

            yield_now().await;
            select! { ready => work() } // poll
            next();
            let result = select! { done => true };
            consume(select! { flag => value }.await);
        }
    });
}
