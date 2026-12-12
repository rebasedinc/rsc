fn f() {
    let fetch = |e| Error { e };
    let msg = result.map_err(|e| Error {
        value: e,
        path: f.display(),
    });
}
