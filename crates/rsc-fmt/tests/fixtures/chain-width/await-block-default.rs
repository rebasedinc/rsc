fn start() {
    let mut join = task::spawn(async { tokio::join!(async { tx.send(COUNT).unwrap() }) });
    let mut try_join = task::spawn(async { tokio::try_join!(async { tx.send(COUNT) }) });
    let mut try_join = task::spawn(async { tokio::try_join!(async { tx.send(COUNT).unwrap() }) });
    let run = tokio::spawn(async move { coordinator.run(|_, _task| ()).await });
}
