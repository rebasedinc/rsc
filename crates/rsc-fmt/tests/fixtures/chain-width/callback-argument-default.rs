fn render() {
    if flag {
        if flag {
            if flag {
                if flag {
                    view.child(h_flex().gap_1().child(Label::new(author_name)).when(
                        has_more,
                        |this| {
                            this.child(
                                Disclosure::new("commit-message-disclosure", is_expanded, counter)
                                    .on_click(cx.listener(|a| apply(a))),
                            )
                        },
                    ));
                }
            }
        }
    }
}
