fn names() {
    let detail = util::disambiguate::compute_disambiguation_details(&unique_uris, |uri, detail| {
        uri.disambiguated_name(detail)
    });
    let details =
        util::disambiguate::compute_disambiguation_details(&unique_uris, |uri, detail| {
            uri.disambiguated_name(detail)
        });
    let details = options
        .compute_disambiguation_details(&unique_uris, |uri, detail| uri.disambiguated_name(detail));
    let details = options.compute_disambiguation_details(&unique_uris, |uri, detail| {
        uri.disambiguated_name(detail)
    })?;
}
fn reserve() {
    if active {
        let replacement =
            context.without::<Result<TypedReg>, _, _>(&[regs::rax()], self, |cx, masm| {
                cx.pop_to_reg(masm, None)
            })??;
        let replacement =
            context.without::<Result<TypedReg>, _, _>(&[regs::rax()], self, |cx, masm| {
                cx.pop_to_reg(masm, None)
            })??;
    }
}
fn notification() {
    if active {
        let dismiss_button_example =
            StatusToast::new("Dismiss Button", cx, |this, _| this.dismiss_button(true));
    }
}
