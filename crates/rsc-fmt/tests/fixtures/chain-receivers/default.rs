async fn run() {
    tokio::spawn(async {}).await.unwrap();
    let hdl = unsafe {
        self.inner
            .get()
            .as_mut()
            .expect("[apply]: called on uninit writer")
    };
    #[allow(unsafe_code)]
    unsafe {
        std::str::from_utf8_unchecked(&self.0)
    };
    let part = Ok(Self(unsafe {
        imp::VMContinuationStack::from_raw_parts(bottom, guard_size, len)?
    }));
    let authorization = request.headers()["authorization"]
        .to_str()
        .expect("valid authorization header")
        .to_string();
    remote
        .add(
            LongRecord {
                long_field: first_parameter,
                second_field: second_parameter,
            },
            worktree_2_dir.clone(),
        )
        .await
        .unwrap();
}
fn single() {
    let x = Ok(unsafe { some::qualified::function_with_a_long_name(bottom, guard_size, len)? });
}
fn nested() {
    let x = Ok(Self(async move {
        some::qualified::function_with_a_long_name(bottom, guard_size, len)?
    }));
}
fn method() {
    rt1.block_on(rt2.wrap(async move { sleep(Duration::from_millis(2)).await }));
}
fn run() {
    if a {
        if b {
            if c {
                let archetype_entity =
                    unsafe { self.archetype_entities.get_unchecked(index as usize) };
                let entity =
                    unsafe { self.table_entities.get_unchecked(self.current_row as usize) };
                let item =
                    unsafe { D::fetch(&query_state.fetch_state, &mut self.fetch, *entity, row) };
            }
        }
    }
    if a {
        let query_lens = unsafe { query_lens_state.query_unchecked_manual(world) }
            .iter_many_inner(self.entity_iter);
    }
}
