fn f0() {
    if guard {
        if guard {
            if guard {
                if guard {
                    if guard {
                        futures.push(
                            async move { Ok(Event::ReadNone(callee_stream_rx.next().await)) }
                                .boxed(),
                        );
                    }
                }
            }
        }
    }
}
fn f1() {
    futures.push(async move { Ok(Event::ReadNone(current_request_receiver.next().await)) }.boxed());
}
fn f2() {
    if guard {
        if guard {
            if guard {
                if guard {
                    if guard {
                        Some(
                            async move {
                                read(vvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvv)
                                    .await
                            }
                            .boxed(),
                        );
                    }
                }
            }
        }
    }
}
fn f3() {
    if guard {
        if guard {
            if guard {
                if guard {
                    if guard {
                        Some(
                            async move {
                                read(
                                    vvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvv,
                                )
                                .await
                            }
                            .boxed(),
                        );
                    }
                }
            }
        }
    }
}
fn f4() {
    let task = async move {
        Ok(Event::ReadNone(
            additional_input_to_poll_from_parent.next().await,
        ))
    }
    .boxed();
}
