fn choose() {
    match ty {
        Value::Ref(RefType {
            kind:
                HeapType::Func
                | HeapType::Extern
                | HeapType::Exn
                | HeapType::ConcreteExn(_)
                | HeapType::NoExn,
            ..
        }) => work(),
        _ => done(),
    }
}
fn choose_record() {
    match ty {
        Value::Ref(
            RefType { kind: Kind::A }
            | RefType {
                kind: Kind::Other(custom_type_identifier_that_describes_a_record),
            },
        ) => work(),
        _ => done(),
    }
}
