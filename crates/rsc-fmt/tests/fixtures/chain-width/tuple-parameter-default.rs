fn compile() {
    if let Some(cache) = cache {
        for build in builds {
            if build.enabled() {
                if cache.ready() {
                    compile_with(
                        move |(
                            engine_id,
                            module_id,
                            debug_pkg,
                            intrinsic,
                            artifacts,
                            job_state,
                        )|
                              -> Result<_> {
                            process()?;
                            Ok(())
                        },
                    );
                    compile_with(move |(engine_id, module_id)| -> Result<_> {
                        process()?;
                        Ok(())
                    });
                }
            }
        }
    }
}
