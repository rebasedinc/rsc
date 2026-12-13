//! Read only the two tables that the selected Clippy driver adds to rustc's help.

use std::collections::{BTreeMap, BTreeSet};

#[derive(PartialEq, Eq)]
pub(super) struct Lint<'a> {
    pub(super) level: &'static str,
    pub(super) description: &'a str,
    pub(super) groups: BTreeSet<String>,
}

fn name(word: &str) -> Result<String, String> {
    let short = word
        .strip_prefix("clippy::")
        .ok_or("expected a qualified Clippy name")?;
    if short.is_empty()
        || short.len() > 256
        || !short
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(format!("invalid Clippy name {word:?}"));
    }
    Ok(word.replace('-', "_"))
}

fn rows<'a>(body: &'a str, header: &[&str]) -> Result<impl Iterator<Item = &'a str>, String> {
    let mut lines = body.trim().lines();
    if !lines
        .next()
        .is_some_and(|line| line.split_ascii_whitespace().eq(header.iter().copied()))
        || !lines.next().is_some_and(|line| {
            line.bytes().all(|b| b == b'-' || b.is_ascii_whitespace())
                && line
                    .split_ascii_whitespace()
                    .map(str::len)
                    .eq(header.iter().map(|s| s.len()))
        })
    {
        return Err(format!("expected Clippy columns {header:?}"));
    }
    Ok(lines.map(str::trim))
}

/// The caller bounds the complete driver output. Each table row consumes distinct input bytes.
pub(super) fn read(output: &str) -> Result<BTreeMap<String, Lint<'_>>, String> {
    let (_, tables) = output
        .split_once("Lint checks loaded by this crate:")
        .ok_or("missing Clippy checks")?;
    let (checks, sets) = tables
        .split_once("Lint groups loaded by this crate:")
        .ok_or("missing Clippy groups")?;
    let mut rules = BTreeMap::new();
    for line in rows(checks, &["name", "default", "meaning"])? {
        let (key, body) = line.split_once(char::is_whitespace).ok_or("missing Clippy level")?;
        let (level, text) = body
            .trim_start()
            .split_once(char::is_whitespace)
            .ok_or("missing Clippy description")?;
        let level = match level {
            "allow" => "Allow",
            "warn" => "Warn",
            "deny" => "Deny",
            other => return Err(format!("unknown Clippy level {other:?}")),
        };
        let rule = Lint {
            level,
            description: text.trim_start(),
            groups: BTreeSet::new(),
        };
        if rules.insert(name(key)?, rule).is_some() {
            return Err(format!("duplicate Clippy rule {key}"));
        }
    }
    let mut groups = BTreeSet::new();
    for line in rows(sets, &["name", "sub-lints"])? {
        let (key, members) = line
            .split_once(char::is_whitespace)
            .ok_or("missing Clippy group members")?;
        let group = name(key)?;
        if rules.contains_key(&group) || !groups.insert(group.clone()) {
            return Err(format!("conflicting Clippy group {group}"));
        }
        for member in members.split(',') {
            let key = name(member.trim())?;
            let rule = rules
                .get_mut(&key)
                .ok_or_else(|| format!("unknown {group} member {key}"))?;
            if !rule.groups.insert(group.clone()) {
                return Err(format!("duplicate {group} member {key}"));
            }
        }
    }
    if rules.is_empty() || groups.is_empty() || rules.values().any(|rule| rule.groups.is_empty()) {
        return Err("incomplete Clippy tables".into());
    }
    Ok(rules)
}

/// Read the generated registration list. Ignore only leading comments and blank lines.
/// The host limits the input to one MiB. An unrecognized row invalidates the list.
pub(super) fn declarations(source: &str) -> Result<BTreeMap<String, &str>, String> {
    let mut lines = source
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .skip_while(|line| line.starts_with("//"));
    if lines.next() != Some("pub static LINTS: &[&::declare_clippy_lint::LintInfo] = &[") {
        return Err("missing Clippy registration list".into());
    }
    let mut declarations = BTreeMap::new();
    for line in lines.by_ref() {
        if line == "];" {
            if declarations.is_empty() || lines.next().is_some() {
                return Err("empty or ambiguous Clippy registration list".into());
            }
            return Ok(declarations);
        }
        let (module, id) = line
            .strip_prefix("crate::")
            .and_then(|row| row.strip_suffix("_INFO,"))
            .and_then(|row| row.rsplit_once("::"))
            .filter(|(module, id)| {
                module.len() <= 256
                    && module.split("::").all(|part| {
                        part.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                            && part
                                .bytes()
                                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                    })
                    && id.len() <= 256
                    && id.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
            })
            .ok_or("invalid Clippy registration")?;
        let name = format!("clippy::{}", id.to_ascii_lowercase());
        if declarations.insert(name, module).is_some() {
            return Err(format!("duplicate Clippy registration {id}"));
        }
    }
    Err("unterminated Clippy registration list".into())
}
