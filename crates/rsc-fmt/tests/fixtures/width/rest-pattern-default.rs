fn f() {
    match error {
        CheckError::RuleLimit {
            rule,
            origin,
            range,
            ..
        } => {
            if let Origin::Workspace { file, range } = origin {
                record(rule, file, range);
            }
        }
        _ => {}
    }
}
