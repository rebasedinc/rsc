fn labels() {
    if outer {
        if active {
            if enabled {
                view.children(
                    path.map(|path| Label::new(path).size(LabelSize::Small).color(Color::Muted)),
                );
                view.children(path.map(|path| Label::new(path).show()));
            }
        }
    }
}
