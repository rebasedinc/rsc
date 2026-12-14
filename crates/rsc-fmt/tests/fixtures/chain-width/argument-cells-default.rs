async fn display() {
    test_round_trip("non-ascii password", &entry, "このきれいな花は桜です").await;
    let row = [
        '␀', '␁', '␂', '␃', '␄', '␅', '␆', '␇', '␈', '␉', '␊', '␋', '␌', '␍', '␎', '␏', '␐', '␑',
        '␒', '␓', '␔', '␕', '␖',
    ];
    let bar = if has_sibling { "│   " } else { "    " };
    let fork_string = if has_sibling {
        "├── "
    } else {
        "└── "
    };
}
