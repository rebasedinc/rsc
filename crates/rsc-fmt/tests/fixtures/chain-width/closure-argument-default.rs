fn test() {
    match a {
        IndicatorKind::Icon(icon) => container
            .child(icon.map(|icon| icon.custom_size(rems_from_px(8_f32)).color(self.color))),
        _ => other,
    }
}
