fn filter() {
    if active {
        if active {
            let stream: LocalBoxFuture<Result<LanguageModelTextStream>> =
                if prompt.trim().to_lowercase() == "delete" {
                    async { Ok(LanguageModelTextStream::default()) }.boxed_local()
                } else {
                    cx.spawn({
                        let model = model.clone();
                        async move |_, cx| {
                            Ok(model.stream_completion_text(request.await, cx).await?)
                        }
                    })
                    .boxed_local()
                };
        }
    }
}
fn single() {
    if active {
        if active {
            let stream: LocalBoxFuture<Result<LanguageModelTextStream>> = if prompt.to_lowercase()
                == "delete"
            {
                async { Ok(LanguageModelTextStream::default()) }.boxed_local()
            } else {
                cx.spawn({
                    let model = model.clone();
                    async move |_, cx| Ok(model.stream_completion_text(request.await, cx).await?)
                })
                .boxed_local()
            };
        }
    }
}
fn body() {
    if active {
        if active {
            let stream: LocalBoxFuture<Result<LanguageModelTextStream>> =
                if prompt.to_lowercase() == "delete" {
                    async { Ok(LanguageModelTextStream::default()) }.boxed_local()
                } else {
                    cx.spawn({
                        let model = model.clone();
                        async move |_, cx| {
                            Ok(model
                                .stream_completion_text_from_model(request.await, cx)
                                .await?)
                        }
                    })
                    .boxed_local()
                };
        }
    }
}
