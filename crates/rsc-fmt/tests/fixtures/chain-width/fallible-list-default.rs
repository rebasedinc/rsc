fn example() {
    let python =
        context.run_with_vars(&[(EnvVars::VIRTUAL_ENV, Some(venv.as_os_str()))], || {
            find_best_python_installation(
                &request,
                environment_preference,
                python_preference,
                None,
                &context.cache,
            )
        })??;
}
