//! Keep deprecation advice distinct from a machine-applicable edit.

use super::{
    AttributeChecks, Meta, NOTE, SINCE, SourceMatch, VERSION,
    arguments::{arguments, string},
    proposal,
};
use std::ops::Range;

// The pin accepts TBD or a complete semantic version. Build identifiers can have leading zeros.
fn valid(version: &[u8]) -> bool {
    if version == b"TBD" {
        return true;
    }
    fn identifiers(value: &str, pre: bool) -> bool {
        value.split('.').all(|s| {
            !s.is_empty()
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && !(pre && s.len() > 1 && s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit()))
        })
    }
    let Ok(mut core) = str::from_utf8(version) else {
        return false;
    };
    if let Some((v, build)) = core.split_once('+') {
        if !identifiers(build, false) {
            return false;
        }
        core = v;
    }
    if let Some((v, pre)) = core.split_once('-') {
        if !identifiers(pre, true) {
            return false;
        }
        core = v;
    }
    let mut fields = core.split('.');
    (0..3).all(|_| {
        fields.next().is_some_and(|s| {
            (s == "0" || !s.starts_with('0')) && s.bytes().all(|b| b.is_ascii_digit()) && s.parse::<u64>().is_ok()
        })
    }) && fields.next().is_none()
}

pub(super) fn check<'a>(checks: &AttributeChecks, meta: Meta<'a>, src: &'a [u8], hits: &mut Vec<SourceMatch<'a>>) {
    let mut since = None;
    let mut note = None;
    if let Some(body) = meta.body {
        if meta.list().is_some() {
            for field in arguments(body) {
                let Some(value) = field.value else { return };
                match field.name {
                    b"since" => {
                        if checks.version
                            && let Some(text) = string(value)
                            && !valid(text)
                        {
                            let mut hit = SourceMatch::new(
                                VERSION,
                                field.range.clone(),
                                "the since field must contain a semver-compliant version",
                            );
                            hit.site = meta.range().start;
                            hits.push(hit);
                        }
                        since = Some(field.range);
                    }
                    b"note" => note = Some(field.range),
                    _ => return,
                }
            }
            if note.is_none() && since.is_none() {
                return;
            }
        } else {
            note = Some(body.range());
        }
    }
    let add = |hit: SourceMatch<'a>, help, existing: Option<Range<usize>>, suffix: &str| {
        let mut first = String::new();
        if let Some(range) = existing {
            let Ok(field) = str::from_utf8(&src[range]) else {
                return hit;
            };
            if meta.list().is_none() {
                first.push_str("note = ")
            }
            first.push_str(field);
            first.push_str(", ");
        }
        let text = format!("#[deprecated({first}{suffix})]");
        proposal(hit.advice(help), "HasPlaceholders", text)
    };
    if checks.note && note.is_none() {
        let hit = SourceMatch::new(
            NOTE,
            meta.range(),
            "`deprecated` attribute without note could be confusing",
        );
        hits.push(add(hit, "add a note", since.clone(), "note = /* note */"));
    }
    if checks.since && since.is_none() {
        let hit = SourceMatch::new(
            SINCE,
            meta.range(),
            "`deprecated` attribute without specifying what version of the crate deprecated the item",
        );
        hits.push(add(hit, "add a version", note, "since = /* version */"));
    }
}
