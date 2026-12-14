fn update() {
    query.on_add(
        move |store,
              Pair {
                  client,
                  connection,
                  flags,
                  ..
              }| {
            store.run();
            finish()
        },
    );
}
fn pair() {
    data.map(|Pair { a, b, .. }| a + b);
}
fn map() {
    data.map(
        |Variant {
             attrs,
             ident,
             fields,
             children,
             ..
         }| {
            visit();
            compute()
        },
    );
}
fn typed() {
    self.run(|arg: Option<Array<{ MAXIMUM_REQUEST_COUNT }>>| {
        work();
        finish()
    });
}
