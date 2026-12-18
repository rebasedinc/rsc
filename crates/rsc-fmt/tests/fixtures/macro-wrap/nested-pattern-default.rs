fn f() {
    assert!(matches!(
        me,
        Self {
            inner: GcRootIndex { .. },
        }
    ));
    assert!(matches!( value, Some(item) if item.ready() ));
    assert!(
        matches!( inner.get(&ShortString::from("content-type")), Some(AMQPValue::LongString(s)) if s.as_bytes() == b"application/json" )
    );
    verify!(
        event!( message => observer.send_with_callback(target, context, payload, completion, state, callback) )
    );
}
