fn f() {
    let (epoch_deadline_reg, epoch_counter_value_reg) =
        self.context.without::<Result<(Reg, Reg)>, M, _>(
            &new_epoch.sig().regs,
            self.masm,
            |masm, context| {
                let value = context.work(masm);
                Ok(value)
            },
        )?;
}
