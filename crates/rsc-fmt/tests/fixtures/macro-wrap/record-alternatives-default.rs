fn check(tag: Tag) {
    let found = matches!(
        tag,
        Tag::A {
            version: (2, ..),
            ..
        } | Tag::B {
            version: None | Some((2, ..)),
            ..
        }
    );
    use_bits(
        mask,
        Flags { bits: 1 }
            | Flags {
                bits: 2,
                clear: 4,
                extra: 8,
            },
    );
    use_bits(mask, Flags { bits: 1 } | Flags { bits: 2 });
}
