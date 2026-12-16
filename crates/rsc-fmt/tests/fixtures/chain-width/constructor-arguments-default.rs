fn test() {
    self.pending
        .push_back(Event::Text(BytesText::from_escaped(std::mem::take(
            &mut self.injected_css,
        ))));
}
