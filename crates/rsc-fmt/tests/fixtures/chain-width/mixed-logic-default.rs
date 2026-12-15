fn f0() {
    status.is_conflicted()
        || status.is_untracked()
            && !matches!(committed_status, Some(TreeDiffStatus::Deleted { .. }));
}
fn f1() {
    status.is_conflicted()
        || status.is_untracked()
            && !matches!(committed_status, Some(TreeDiffStatus::Deleted { .. }));
}
