fn make() {
    trials.push(Trial::test(
        format!("run every test in {}", path.display()),
        {
            let path = path.clone();
            move || run_test(&path)
        },
    ));
}
