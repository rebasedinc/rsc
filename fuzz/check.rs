//! Checks physical source coverage and malformed encoding recovery.

use rsc_syntax::{Edition, Error, Kind, lex};

/// Every byte survives each edition. A split inside a valid scalar would add malformed bytes.
/// The placeholders of a string stay inside its token.
pub(crate) fn input(bytes: &[u8]) {
    let invalid_bytes = |s: &[u8]| s.utf8_chunks().map(|chunk| chunk.invalid().len()).sum::<usize>();
    let expected_invalid = invalid_bytes(bytes);
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        let mut offset = 0;
        let mut seen_invalid = 0;
        for token in lex(bytes, edition) {
            assert_eq!(token.range.start, offset);
            assert!(token.range.end > offset && token.range.end <= bytes.len());
            offset = token.range.end;
            let text = str::from_utf8(&bytes[token.range.clone()]);
            if let (Kind::Literal(form), Ok(text)) = (token.kind, text) {
                // Each placeholder and each error consumes text. A range must select whole characters.
                let read: Vec<_> = form.placeholders(text).into_iter().flatten().collect();
                assert!(read.len() <= text.len());
                for placeholder in read {
                    let ranges = match placeholder {
                        Ok(p) => [Some(p.value), p.precision, p.width].map(|a| a.map(|a| a.range)),
                        Err(error) => [Some(error.range), None, None],
                    };
                    assert!(ranges.into_iter().flatten().all(|r| text.get(r).is_some()));
                }
            }
            let actual = invalid_bytes(&bytes[token.range]);
            assert_eq!(token.error == Some(Error::InvalidUtf8), actual != 0);
            seen_invalid += actual;
        }
        assert_eq!(offset, bytes.len());
        assert_eq!(seen_invalid, expected_invalid);
    }
}
