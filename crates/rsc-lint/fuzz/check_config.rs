//! Check that the configuration reader keeps each range inside the input and reads its own values again.

use rsc_lint::clippy::config::{
    ClippyConfig,
    toml::{self, Item, Table, Value},
};

fn ranges(table: &Table, len: usize) {
    for entry in &table.entries {
        assert!(entry.range.start <= entry.range.end && entry.range.end <= len);
        item(&entry.item, len);
    }
}

fn item(item: &Item, len: usize) {
    assert!(item.range.start <= item.range.end && item.range.end <= len);
    match &item.value {
        Value::Array(items) => items.iter().for_each(|i| self::item(i, len)),
        Value::Table(table) => ranges(table, len),
        _ => {}
    }
}

pub(super) fn input(bytes: &[u8]) {
    let (config, problems) = ClippyConfig::read(bytes);
    for problem in &problems {
        assert!(problem.range.start <= problem.range.end && problem.range.end <= bytes.len());
    }
    // A threshold that the file sets validly fits its type.
    assert!(
        config
            .integer("const-literal-digits-threshold")
            .is_some_and(|v| u32::try_from(v).is_ok())
    );
    if let Ok(text) = std::str::from_utf8(bytes) {
        let (table, problems) = toml::parse(text);
        ranges(&table, text.len());
        for problem in &problems {
            assert!(problem.range.start <= problem.range.end && problem.range.end <= text.len());
        }
        // A string value that the reader read keeps the same value when read again from its own text.
        if problems.is_empty() {
            for entry in &table.entries {
                if let (Value::String(value), Some(text)) = (&entry.item.value, text.get(entry.item.range.clone())) {
                    let again = toml::parse(&format!("k = {text}")).0;
                    assert_eq!(
                        again.get("k").map(|e| &e.item.value),
                        Some(&Value::String(value.clone()))
                    );
                }
            }
        }
    }
}
