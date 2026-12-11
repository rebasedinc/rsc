mod ext {
    fn prepare() {
        if installed_wasi_sdk_version(wasi_sdk_dir) == Some(format!("{WASI_SDK_VERSION}.0"))
            && fs::metadata(clang_path).is_ok_and(|metadata| metadata.is_file())
        {
            return Ok(());
        }
        done();
    }
}
mod session {
    impl Editor {
        fn focus() {
            if guard {
                if WorkspaceSettings::get(None, cx).restore_on_startup
                    != RestoreOnStartupBehavior::None
                {
                    work();
                }
            }
        }
    }
}
impl Locator {
    fn check() {
        let valid_program = build_config.command.starts_with("$ZED_")
            || Path::new(&build_config.command)
                .file_name()
                .is_some_and(|name| name.to_str().is_some_and(|path| path.starts_with("python")));
        if !valid_program || build_config.args.iter().any(|arg| arg == "-c") {
            return None;
        }
    }
}
fn check() {
    let valid = first_predicate_with_a_long_name(input)
        && second_predicate_with_a_long_name(input)
        && third_predicate(input);
    if first(a) && second(a)
        || fallback_with_a_long_name(input) && second_fallback_with_a_long_name(input)
    {
        take();
    }
    if ready(&it) && !done() {
        stop();
    }
    let v = (first_condition_with_a_long_name(input) || second_condition_with_a_long_name(input))
        && ok();
}
