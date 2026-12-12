fn f() {
    let enabled = a
        && b
        && long_check(|x| {
            let val = g(x);
            active(val)
        });
    let result = (old_diff_transforms.start().0 >= edit.old.end)
        && match old_diff_transforms.item() {
            Some(old) => {
                let x = v;
                old.diff() == x
            }
            None => false,
        };
}
