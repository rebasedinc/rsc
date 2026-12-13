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
fn create() {
    if write {
        if ready {
            if active {
                if seen.insert(hash) {
                    let mut output =
                        io::BufWriter::new(fs::File::create(&output_path).with_context(|| {
                            format!("failed to create file: {}", output_path.display())
                        })?);
                }
            }
        }
    }
}
fn release() {
    pool.memories.deallocate_many(
        self.memories
            .into_iter()
            .map(|(id, image, bytes_resident)| {
                check();
                finish()
            }),
    );
    pool.memories.deallocate_many(self.memories.into_iter().map(
        |(slot, image, bytes_resident)| {
            check();
            finish()
        },
    ));
}
fn transmit() {
    if ready {
        if active {
            futures.push(Box::pin(
                control_tx
                    .write_one(Control::ReadStream("d".into()))
                    .map(|v| {
                        assert!(v.is_none());
                    }),
            ));
        }
    }
}
