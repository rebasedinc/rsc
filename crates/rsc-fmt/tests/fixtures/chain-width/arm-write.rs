fn explain() {
    match kind {
        Missing(value) => {
            match access {
                Field(key) => write!(
                    f,
                    "{} {} {}",
                    if let Some("a" | "e" | "i" | "o" | "u") = key.get(0..1) {
                        "an"
                    } else {
                        "a"
                    },
                    value,
                    key
                ),
                _ => write!(f, "invalid")
            }
        }
        _ => {}
    }
}
