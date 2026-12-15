fn directory() {
    let directory =
        cli.top_level.global_args.directory.clone().or_else(|| {
            std::env::var_os(EnvVars::UV_WORKING_DIRECTORY).map(std::path::PathBuf::from)
        });
    let short = cli
        .args
        .clone()
        .or_else(|| std::env::var_os(EnvVars::UV_WORKING_DIRECTORY).map(std::path::PathBuf::from));
    let other = cli
        .top_level
        .global_args
        .directory
        .clone()
        .or_else(|| std::env::var_os(EnvVars::PROJECT_DIRECTORY).map(std::path::PathBuf::from));
}
