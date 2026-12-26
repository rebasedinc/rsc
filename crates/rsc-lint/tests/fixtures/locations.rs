//! Changes under an isolated policy.
use super::Finding;
pub(super) fn isolated(rule: &str, rows: &mut Vec<Finding>) {
    use super::super::batches::MACHINE;
    use super::super::corpus::warning;
    match rule {
        "clippy::question_mark" => {
            *rows = vec![
                warning(
                    "clippy::question_mark",
                    489..517,
                    "this block may be rewritten with the `?` operator",
                    &[(489..517, MACHINE, "v?;")],
                ),
                warning(
                    "clippy::question_mark",
                    1153..1181,
                    "this block may be rewritten with the `?` operator",
                    &[(1153..1181, MACHINE, "n?;")],
                ),
            ]
        }
        "clippy::unicode_not_nfc" => {
            *rows = vec![
                warning(
                    "clippy::unicode_not_nfc",
                    129..134,
                    "non-NFC Unicode sequence detected",
                    &[],
                ),
                warning(
                    "clippy::unicode_not_nfc",
                    356..361,
                    "non-NFC Unicode sequence detected",
                    &[],
                ),
            ]
        }
        _ => {}
    }
}
