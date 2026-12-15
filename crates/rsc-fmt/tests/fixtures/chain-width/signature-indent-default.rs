fn generate() {
    if active {
        let mul_i64x2_fallback = |this: &mut Self,
                                  context: &mut CodeGenContext<Emission>|
         -> Result<()> {
            this.context(|this| {
                this.asm
                    .xmm_vpadd_rrr(tmp1.inner(), tmp2, writable!(lhs.reg), OperandSize::S64);
            });
            Ok(())
        };
        let mul_i32x4_fallback =
            |this: &mut Self, context: &mut CodeGenContext<Emission>| -> Result<()> {
                this.context(|this| {
                    this.asm
                        .xmm_vpadd_rrr(tmp1.inner(), tmp2, writable!(lhs.reg), size);
                });
                Ok(())
            };
    }
}
