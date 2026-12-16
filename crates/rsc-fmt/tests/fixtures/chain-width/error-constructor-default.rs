fn example() {
    let (change_kind, responsible_actor) =
        commit
            .detect_automated_change()
            .ok_or(ReviewFailure::UnexpectedZippyAction(
                AutomatedChangeFailure::NoMentionInTitle,
            ))?;
}
