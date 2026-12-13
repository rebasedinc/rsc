fn f() {
    let output = fs::File::create(f)
        .map_err(|e| Errors::from_io(e, describe("unable to create the file")))?;
    let output = Box::new(
        fs::File::create(f).map_err(|e| Errors::from_io(e, describe("cannot create file")))?,
    );
    let output = Box::new(
        fs::File::create(f)
            .map_err(|e| Errors::from_io(e, describe("unable to create the file")))?,
    );
    let output =
        Box::new(fs::File::create(f).map_err(|e| {
            Errors::from_io(e, describe("unable to create the output file on disk"))
        })?);
}
