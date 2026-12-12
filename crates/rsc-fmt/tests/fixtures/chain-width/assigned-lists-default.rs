fn overload() {
    let x =
        wrap(simple::<i16>.into_function().with_overload(
            simple::<i16>.into_function().with_overload(
                simple::<i16>.into_function().with_overload(
                    one, two, three, four, five, six, seven, eight, nine, ten, eleven, twelve,
                ),
            ),
        ));
}
fn display() {
    let result = wrap(
        display.build().call(
            display
                .build()
                .call(display.build().call(display.build().call(
                    one, two, three, four, five, six, seven, eight, nine, ten, eleven, twelve,
                ))),
        ),
    );
}
fn chain() {
    let result =
        Ok(renderer
            .one()
            .two()
            .chain(renderer.one().two().chain(renderer.one().two().chain(
                one, two, three, four, five, six, seven, eight, nine, ten, eleven, twelve,
            ))));
}
fn publish() {
    let result =
        publish_to_renderer(renderer.chain(renderer.chain(renderer.chain(renderer.chain(
            one, two, three, four, five, six, seven, eight, nine, ten, eleven, twelve,
        )))));
}
fn frames() {
    let x =
        wrap(
            renderer.render_frame(renderer.render_frame(renderer.render_frame(
                renderer.render_frame(renderer.render_frame(
                    one, two, three, four, five, six, seven, eight, nine, ten, eleven, twelve,
                )),
            ))),
        );
    let x = wrap(
        renderers.render_frame(renderer.render_frame(renderer.render_frame(
            renderer.render_frame(renderer.render_frame(
                one, two, three, four, five, six, seven, eight, nine, ten, eleven, twelve,
            )),
        ))),
    );
    let x =
        wrap(
            renderer
                .clone()
                .chain(
                    renderer
                        .clone()
                        .chain(renderer.clone().chain(renderer.clone().chain(
                            renderer.clone().chain(
                                one, two, three, four, five, six, seven, eight, nine, ten, eleven,
                                twelve,
                            ),
                        ))),
                ),
        );
}
