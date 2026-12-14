fn locate() {
    if ready {
        if active {
            if valid {
                let Some(context_offset) =
                    disambiguate_by_line_number(&candidates, hunk.start_line, &|offset| {
                        content[..offset].matches('x').count() as u32
                    })
                else {
                    return;
                };
            }
        }
    }
}
