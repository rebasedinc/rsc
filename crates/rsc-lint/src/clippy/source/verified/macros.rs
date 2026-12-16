use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, names: &[&str]) {
    if names.is_empty() {
        return;
    }
    for m in items(root).filter(|m| word(*m, "mod")) {
        for i in items(m).filter(|i| word(*i, "use")) {
            if let Some(a) = child(i, N::Attribute)
                && src(a) == "#[macro_use]"
                && let Some(path) = src(i).split_once("use ").and_then(|(_, s)| s.strip_suffix(';'))
                && nodes(m, N::Expression).any(|e| src(e).split_once('!').is_some_and(|(k, _)| names.contains(&k)))
            {
                let imports = if names.len() == 1 {
                    names[0].to_owned()
                } else {
                    format!("{{{}}}", names.join(", "))
                };
                out.add(
                    "clippy::macro_use_imports",
                    "`macro_use` attributes are no longer needed in the Rust 2018 edition",
                    a.range(),
                )
                .replace(REVIEW, format!("use {path}::{imports};"));
            }
        }
    }
}
