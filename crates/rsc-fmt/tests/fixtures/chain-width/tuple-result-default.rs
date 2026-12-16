trait Pixel {
    fn channels4(
        &self,
    ) -> (
        Self::Subpixel,
        Self::Subpixel,
        Self::Subpixel,
        Self::Subpixel,
    );
    fn channels3(&self) -> (Self::Subpixel, Self::Subpixel, Self::Subpixel);
    fn empty() -> (
        Self::Subpixel,
        Self::Subpixel,
        Self::Subpixel,
        Self::Subpixel,
    );
}
fn traps(
    &mut self,
) -> (
    TrapTranslator<'_, VMComponentOffsets<u8>>,
    &mut FunctionBuilder<'a>,
) {
    todo!()
}
