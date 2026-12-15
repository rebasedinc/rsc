fn insert() {
    let result = self
        .bucket(hash)
        .entry(key, hash, || value, |_, v| v.clone());
    let task = self.bucket_array_ref(hash).insert_if_not_present_and(
        key,
        hash,
        || value,
        |_, v| v.clone(),
    );
}
