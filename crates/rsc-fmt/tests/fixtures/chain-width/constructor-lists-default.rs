fn f0() {
    Some(texture_2d_multisampled(TextureSampleType::Float {
        filterable: false,
    }));
}
fn f1() {
    Some(texture_2d(TextureSampleType::Float { filterable: false }));
}
fn f2() {
    content_size.set(NodeMeasure::Custom(Box::new(TextInputMeasure {
        width,
        height,
    })));
}
fn f3() {
    ApplyReply::ok(
        GroupDetails {
            group: GroupResponse {
                id: id as u32,
                partitions_count,
                members_count: 0,
                name: self.name.clone(),
            },
            members: Vec::new(),
        }
        .to_bytes(),
    );
}
fn f4() {
    let body = CreateStreamRequest {
        name: WireName::new(name).unwrap(),
        options: WireOptions::empty(),
    }
    .to_bytes();
}
fn f5() {
    let body =
        NNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNN { name, options };
}
