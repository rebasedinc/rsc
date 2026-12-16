fn example() {
    if ready {
        builder = builder.with_auto_sign_in(LoginSettings::Enabled(
            Credentials::UsernameAndPassword(config.username, config.password.into()),
        ));
    }
}
