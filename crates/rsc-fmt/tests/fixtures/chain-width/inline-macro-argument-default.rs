fn mirror() {
    if ready {
        let value = SafeUrl::parse(
            format!("{}{}", repository_url_base.trim_end_matches('/'), suffix).as_str(),
        );
    }
}
