impl Mixer {
    fn blend(&mut self) {
        let weights = self.stack_morph_target_weights.drain(
            (self.stack_morph_target_weights.len() - self.morph_target_count.unwrap() as usize)..,
        );
        self.stack_morph_target_weights.drain(start..);
    }
}
