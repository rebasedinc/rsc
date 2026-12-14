fn choose() {
    let current_cursor_editable_region_offset =
        if let (Some(editable_region), Some(cursor_in_patch)) =
            (old_editable_region, *cursor_in_patch)
        {
            lookup(editable_region)
        } else {
            *cursor_in_patch
        };
}
fn assign() {
    let (block, number) =
        if let ValueData::Param { num, block, .. } = ValueData::from(self.values[val]) {
            (block, num)
        } else {
            panic!()
        };
}
fn select() {
    let region = if let (Some(editable_region), Some(cursor_in_patch)) =
        (old_editable_region, *cursor_in_patch)
    {
        request()
    } else {
        fallback()
    };
}
