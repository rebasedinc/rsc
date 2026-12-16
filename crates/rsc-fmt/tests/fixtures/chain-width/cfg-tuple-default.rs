fn draw() {
    if a {
        if b {
            if c {
                camera.insert((
                    settings,
                    #[cfg(all(
                        feature = "webgl2",
                        target_arch = "wasm32",
                        not(feature = "webgpu")
                    ))]
                    Mode::Off,
                ));
            }
        }
    }
}
