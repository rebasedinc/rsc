fn labels() {
    let advice = "▲ ▼ move the selected item, Enter accepts it, and Escape returns to the menu";
    let advice =
        "▲ ▼ move the selected item, Enter accepts it, and Escape returns to the previous view.";
    let label = "Download all the missing fonts to see the complete list of family members. 👨‍👩‍👧‍👦";
    let label = "Download all the missing fonts to see the complete list of family members. 👨🏾‍🦰🎨";
    window.child(
        div()
            .text_size(px(32.))
            .child("These font samples contain emoji: 😀 👨‍👩‍👧‍👦"),
    );
}
fn pick(count: usize, mut random_source: Generator) {
    let icon = match count {
        33..=45 => ['✋', '✅', '❌', '❎', '⭐']
            .choose(&mut random_source)
            .copied(),
        _ => None,
    };
}
fn families(grapheme: &str) -> bool {
    matches!(
        grapheme,
        "👩‍👩‍👧‍👧" | "👨‍👨‍👦‍👦"
            | "👨‍👩‍👧‍👦"
            | "👨‍👨‍👧‍👦"
            | "👩‍👩‍👦‍👦"
            | "👩‍👩‍👧‍👦"
    )
}
