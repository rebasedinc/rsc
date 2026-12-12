fn make_font_from_font_collection(
    &Font {
        ref family,
        ref features,
        ref fallbacks,
        weight,
        style,
    }: &Font,
    collection: &IDWriteFontCollection1,
    factory: &IDWriteFactory5,
    system_font_collection: &IDWriteFontCollection1,
    system_ui_font_name: &SharedString,
) -> Option<FontInfo> {
    go()
}
