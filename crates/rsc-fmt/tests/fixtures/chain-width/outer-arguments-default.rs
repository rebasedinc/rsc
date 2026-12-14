fn position() {
    let position = snapshot.anchor_before(Point::new(
        end_row.0,
        start_column.min(snapshot.line_len(end_row)),
    ));
    let point = Point::new(end_row.0, start_column.min(snapshot.line_len(end_row)));
}
fn compile() {
    if enabled {
        if let Some(module) = module {
            module.define_function_with_control_plane(
                fid,
                &mut context,
                &mut Default::default(),
            )?;
        }
    }
}
fn combine() {
    if ready {
        match (a, b) {
            (Some(tx), Some(ty)) => Ok(self.set_type(x, ty.ty())? | self.set_type(y, tx.ty())?),
            _ => Ok(false),
        }
    }
}
fn options() {
    menu.context(editor).when(
        cx.has_flag::<PredictEditsRatePredictionsFeatureFlag>(),
        |this| this.action("Rate Predictions", RatePredictions.boxed_clone()),
    );
}
fn apply() {
    self.update(cx, |this, cx| {
        Arc::make_mut(&mut display_map.semantic_token_highlights)
            .insert(buffer_id, (Arc::from(token_highlights), Arc::new(interner)));
    });
}
