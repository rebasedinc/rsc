fn verify() {
    invoke(|ctx| {
        assert_eq!(
            multibuffer.all_buffers_iter().collect::<Vec<_>>(),
            vec![buffer.clone()]
        );
    });
    assert_eq!(
        multibuffer.all_buffers_iter().collect::<Vec<_>>(),
        vec![buffer.clone()]
    );
}
