fn nested() {
    apply(
        key,
        Rc::new(Request {
            queue: server.queue.clone(),
            data: payload.clone(),
        }) as _,
        cx,
    );
    apply(key, Rc::new(Request { id }) as _, cx);
    add(
        image,
        Parameters::from_sigma(if sigma == 0.0 { 0.8 } else { sigma }),
    );
    add(
        image,
        GaussianBlurParameters::new_from_sigma(if sigma == 0.0 { 0.8 } else { sigma }),
    );
    add(image, Params::new(if a { b } else { c }));
    update(
        Some(if hovered {
            ScrollbarThumbState::Hovered
        } else {
            ScrollbarThumbState::Idle
        }),
        cx,
    );
}
