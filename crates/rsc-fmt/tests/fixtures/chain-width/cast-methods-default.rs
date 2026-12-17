fn update() {
    if active {
        if ready {
            if selected {
                window
                    .resolution
                    .set_scale_factor_and_apply_to_physical_size(
                        winit_window.scale_factor() as f32
                    );
                window
                    .resolution
                    .set_scale_factor_and_apply_to_physical_sizes(
                        winit_window.scale_factor() as f32
                    );
            }
        }
    }
}
fn handle() {
    if active {
        if ready {
            if selected {
                Some(
                    Rc::new(WindowsDisplay::new(Self::display_id_for_monitor(handle))?)
                        as Rc<dyn PlatformDisplay>,
                )
            }
        }
    }
}
