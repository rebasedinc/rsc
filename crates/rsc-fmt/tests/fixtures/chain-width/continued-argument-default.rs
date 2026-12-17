impl Table {
    fn draw(&self) {
        if enabled {
            if visible {
                menu.add(|cx| {
                    let menu = toggle_entry(
                        menu.separator(),
                        "Display multiline rows",
                        Some(
                            "Rows can expand to show all text. \
                             When disabled, only the first line is visible — point at a cell to read its full text.",
                        ),
                        settings.multiline_cells_enabled,
                        &view_entity,
                        |settings| {
                            settings.multiline_cells_enabled = !settings.multiline_cells_enabled
                        },
                    );
                });
            }
        }
    }
}

fn load() {
    return Err("A time source is required to check the download speed.\
         Supply a different time source for the client or disable the speed check before continuing."
        .into());
}
