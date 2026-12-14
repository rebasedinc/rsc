fn choose() {
    let scripts = context
        .venv
        .join(if enabled { scripts_path } else { "bin" });
    let scripts = context.venv.join(if enabled { path } else { "bin" });
}
fn opacity() {
    if ready {
        if visible {
            if active {
                let color = self.background.blend(colors.text.alpha(if selected_item {
                    0.08
                } else {
                    0.16
                }));
            }
        }
    }
}
fn attributes() {
    config
        .view()
        .set_attribute("input", if ready { "text" } else { "none" });
}
fn interpolate() {
    self.core
        .sample_with(t, |x, y, t| if t >= 1.0 { y.clone() } else { x.clone() });
}
fn request() {
    let url = client.http_client().build_zed_llm_url(
        "/edit_prediction_experiments",
        &[("is_jumps_api", if is_jumps_api { "true" } else { "false" })],
    )?;
}
