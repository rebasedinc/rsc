fn documents() {
    let results = base
        .iter()
        .filter(|item| !item.is_empty())
        .chain(entries.iter().map(|(key, rows)| {
            index::DocumentRecord {
                name: std::sync::Arc::from(std::path::Path::new(key)),
                limit: 1000,
                items: rows
                    .iter()
                    .map(|entry| index::DocumentItem {
                        item: entry.label.clone(),
                        value: entry.value.clone(),
                        tag: 99,
                    })
                    .collect(),
            }
        }))
        .collect();
    let controls = base
        .iter()
        .filter(|item| !item.is_empty())
        .chain(entries.iter().map(|(key, rows)| index::DocumentRecord {
            name: std::sync::Arc::from(std::path::Path::new(key)),
            limit: 1000,
            items: rows,
        }))
        .collect();
}
