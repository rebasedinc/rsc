impl Parser {
    fn mark(&self) {
        if ready {
            let check = |x| unsafe { *x.ptr } != 0
                && self.current_token_has_a_valid_length_for_its_encoding;
        }
    }
}
