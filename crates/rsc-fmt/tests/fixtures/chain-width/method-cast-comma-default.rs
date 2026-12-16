fn load() {
    let provider = Some(currently_active_text_conversion_provider.call()
        as Box<dyn TextConversionProvider + Send + Sync>);
}
