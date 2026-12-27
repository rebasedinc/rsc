fn build() {
    let slot =
        // The first entry belongs to the caller.
        values.get(1);
    let alias = /* keep this name */ slot;
    let result = copy_slot(alias);
}
