fn tuples() {
    let _ = Ok((
        res.map(BodyExt::boxed_unsync),
        Box::new(async { Ok(()) }) as Box<dyn Future<Output = _> + Send>,
    ));
    let _ = Ok((
        res,
        Box::new(async { Ok(()) }) as Box<dyn Future<Output = _> + Send>,
    ));
    let _ = Ok((res, Box::new(async { Ok(()) }) as Box<dyn Future>));
}
fn convert() {
    if enabled {
        if live {
            if ready {
                Ok((
                    value.map(Transform::apply_now),
                    Box::new(task) as Box<dyn Future<Output = _> + Send>,
                ))
            }
        }
    }
}
