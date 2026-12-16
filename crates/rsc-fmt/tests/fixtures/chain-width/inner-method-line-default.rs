fn example() {
    if ready {
        let item =
            input
                .into_iter()
                .map(|entry| compute(entry))
                .chain(next.installed.iter().map(|entry| {
                    PackageChangeReport::from_dist(entry, PackageChangeAction::Installed)
                }))
                .collect();
    }
}
