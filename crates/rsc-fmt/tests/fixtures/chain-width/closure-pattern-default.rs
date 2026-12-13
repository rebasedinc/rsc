impl Fields {
    fn build(&self) {
        let fields =
            self.skipped
                .iter()
                .map(|(reflection_index, SkippedFieldDef { default_fn })| {
                    quote! {(
                        #reflection_index,
                        #path::SkippedField::new(#default_fn)
                    )}
                });
    }
}
