fn layout() {
    view.child(
        h_flex().gap().size(width).child(
            div()
                .max_w_96()
                .overflow_x_hidden()
                .text_ellipsis()
                .child(Headline::new(self.operation.clone()).size(HeadlineSize::XSmall)),
        ),
    );
    if flag {
        if flag {
            if flag {
                if flag {
                    view.child(h_flex().gap().size(width).child(
                        div().max_w_96().overflow_x_hidden().text_ellipsis().child(
                            Headline::new(self.operation.clone()).size(HeadlineSize::XSmall),
                        ),
                    ));
                }
            }
        }
    }
}
