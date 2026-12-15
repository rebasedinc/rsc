fn report() {
    item.progress_bar
        .set(format!("{}{} {}", "  ".repeat(item.indent), "✔", item.key));
}
