impl Name {
    fn normalize(&self) {
        if let Some(dash_position) = self.0.find('-') {
            owned_string.extend(self.0[dash_position + 1..].chars().map(|character| {
                if character == '-' {
                    '_'
                } else {
                    character
                }
            }));
        }
    }
}
fn letters() {
    output_buffer.extend(letters.chars().map(
        |character| {
            if character == '-' {
                '_'
            } else {
                character
            }
        },
    ));
    normalized_string
        .extend(letters.map(|character| if character == '-' { '_' } else { character }));
}
