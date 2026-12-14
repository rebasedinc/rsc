fn find() {
    if ready {
        let unittest_method_name = variables.get(&VariableName::Custom(Cow::Borrowed(
            "_unittest_method_name",
        )));
        let short = variables.get(&VariableName::Custom(Cow::Borrowed("name")));
        deps.set_trailing(&{
            let mut comments = read();
            comments.next()
        });
    }
}
