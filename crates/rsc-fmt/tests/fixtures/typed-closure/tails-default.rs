fn choose() {
    let pair = || (x, y);
    let sum = || x + y;
    let empty = || check(x) == 0;
    callback(|z| z.as_ref() as &dyn Subject);
    let tail = values.iter().map(|v| (v, 1)).collect();
    result.and_then(|value| match value {
        None => Err("oops"),
        Some(v) => Ok(v),
    });
    callback(|x| {
        x + y;
    });
    callback(|x| {
        log(x);
        x + y
    });
    callback(|x| -> u32 { x + y });
}
