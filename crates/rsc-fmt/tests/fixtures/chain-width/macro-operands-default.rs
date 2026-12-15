fn macros() {
    let (writer, reader, errors, completion) =
        try_join!(write_stdin, read_stdout, read_stderr, wait_for_status)?;
    let should_keep_original_error =
        matches!(pending_state_error.as_ref(), Some(SdkError::StateLatched))
            || (pending_state_error.is_none() && state_latched);
    metadata.target = format!(
        "{}-generic-unknown",
        target_lexicon::Triple::host().architecture
    )
    .into();
    let use_text = vim_mode
        || matches!(
            platform_style,
            PlatformStyle::Linux | PlatformStyle::Windows
        );
    let keep_result = matches!(
        value,
        FirstLongAlternativeName
            | SecondVeryLongAlternativeName
            | LastAlternativeName
            | AnotherWayToTest
    );
    let is_match = matches!(
        value,
        "A | B inside a literal must stay here" | "The second literal can have its own | bar"
    );
    let origin_with_offset = base_origin
        + point(
            px(0.),
            item_height * remaining_sections.len() + vertical_adjustment,
        );
    text.chars()
        .next()
        .is_some_and(|ch| matches!(ch, '。' | '、' | '，' | '？' | '！' | '：' | '；' | '…'))
}
