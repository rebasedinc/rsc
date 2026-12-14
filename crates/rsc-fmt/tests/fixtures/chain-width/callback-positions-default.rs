fn collect() {
    normalized.extend(combine(iter::once(requirement).chain(iter::from_fn(
        || requirements.next_if(|requirement| requirement.name == name),
    ))));
    normalized.extend(normalize_entries(iter::once(requirement).chain(
        iter::from_fn(|| requirements.next_if(|requirement| requirement.name == name)),
    )));
    normalized.extend(normalize_package_requirements(
        iter::once(requirement).chain(iter::from_fn(|| {
            requirements.next_if(|requirement| requirement.name == name)
        })),
    ));
}
