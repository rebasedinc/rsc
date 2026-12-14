fn indent() {
    let indent_width = text[..prev_item_range.start_byte].rfind('\n').map_or(
        prev_item_range.start_point.column,
        |idx| {
            prev_item_range.start_point.column
                - text[idx + 1..prev_item_range.start_byte].trim_start().len()
        },
    );
    self.context.without::<Result<(Reg, Reg)>, M, _>(
        &new_epoch.sig().regs,
        self.masm,
        |cx, masm| Ok((cx.any_gpr(masm)?, cx.any_gpr(masm)?)),
    );
    self.auto_login
        .as_ref()
        .map_or(AutoLogin::Disabled, |login| {
            AutoLogin::Enabled(Credentials::UsernamePassword(
                login.username.clone(),
                login.password.clone().into(),
            ))
        });
    let x = text[..prev_item_range.start_byte]
        .rfind('x')
        .map_or(prev_item_range.start_point.column, |idx| {
            idx + first + prev_item_range.start_point.column
        });
}
