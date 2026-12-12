fn f() {
    let position = |role: ClusterNodeRole| metadata.nodes.iter().position(|node| node.role == role);
    let target_to_text =
        |(i, target): (usize, &Target)| target.text_span(AVAILABLE_KEYS[i].name, style.clone());
    let lookup_binding =
        |binding_id: BindingId| expansion.bindings[binding_id.index()].clone().unwrap();
    let is_sorted =
        |actions: &[Command]| actions.windows(2).all(|pair| pair[0].name <= pair[1].name);
    let paragraph_start_point =
        |row: u32| Point::new(row, snapshot.indent_size_for_line(MultiBufferRow(row)).len);
}
