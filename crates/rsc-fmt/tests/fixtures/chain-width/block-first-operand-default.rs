impl Parser {
    fn take(&self) {
        let len = (0..)
            .take_while(
                |&i| unsafe { *ptr.add(i) } == self.current_token_value_before_the_line_ending,
            )
            .count();
        callback(
            |x| unsafe { *x.ptr } != 0 && self.current_token_has_valid_length,
            done,
        );
    }
}
