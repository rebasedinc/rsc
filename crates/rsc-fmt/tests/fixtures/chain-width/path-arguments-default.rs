fn processors() {
    let task = Builder::prepare::<
        HashMap<String, CompletionCallbackWithSomeVeryLongDataAndConfiguration>,
    >(&param)
    .run();
    let t =
        parser::read::<HashMap<String, IncomingMessageWithSeveralKeyValuePairs>>(&contents_text)
            .unwrap();
    self.start_internal(
        None::<
            fn(
                IggyClient,
            )
                -> std::future::Ready<Result<(), Box<dyn std::error::Error + Send + Sync>>>,
        >,
    )
    .await?;
    processor.register_processor::<assets::processor::LoadTransformAndSave<
        ImageLoader,
        assets::transformer::IdentityAssetTransformer<Image>,
        output::CompressedImageSaver,
    >>(output::CompressedImageSaver.into());
    if ready {
        if enabled {
            app.earlier(x)
                .register_asset_processor::<LoadTransformAndSave<
                    CoolTextLoader,
                    CoolTextTransformer,
                    CoolTextSaver,
                >>(LoadTransformAndSave::new(
                    CoolTextTransformer,
                    CoolTextSaver,
                ))
                .run();
            batches.each(window, |app, cx| {
                let package_json = serde_json_lenient::from_str::<
                    HashMap<String, serde_json_lenient::Value>,
                >(&contents_text)
                .unwrap();
                schedule.order().filter(phase).ambiguous_with(
                    render::sprite_pipeline::queue_material2d_meshes::<
                        render::sprite_pipeline::ColorMaterial,
                    >,
                );
            });
        }
    }
}
