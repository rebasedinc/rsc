fn receive() {
    let item = Info {
        validated_arguments_for_model:
            response::stream::LanguageModelToolUseInput::VerifiedArguments(input),
        extra: true,
    };
    let fallback = Info {
        default_arguments_for_model: response::stream::LanguageModelToolUseInput::VerifiedArguments(
        ),
        extra: false,
    };
    append_completion_to_active_session(responses::ResponseInputContent::InputText {
        text: text.clone(),
    });
    messages.push(
        responses::completion::LanguageModelToolUseArguments::Verified { text: text.clone() },
    );
    window.dispatch_action(
        Box::new(zed_actions::OpenZedUrl { url: url.into() }),
        application_context,
    );
}
fn convert() {
    match event {
        Ok(value) => Ok(value),
        Err(error) if retry => Ok(responses::completion::LanguageModelToolUseJsonParseErrors {
            id: error.id,
            raw_input: error.input,
        }),
        Err(error) => Ok(
            responses::completion::LanguageModelToolUseInputParseErrors {
                id: error.id,
                raw_input: error.input,
            },
        ),
    }
}
