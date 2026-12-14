fn connect() {
    if ready {
        if online {
            let (connection_id, handle_io, mut incoming_rx) =
                this.peer.add_connection(connection, {
                    let id = peer.id();
                    save(id);
                    id
                });
        }
    }
    let hash_table =
        crate::constant_hash::generate_table(all_inst.iter(), all_inst.len(), |inst| {
            constant_hash::simple_hash(&inst.name)
        });
    if ready {
        let icon_example = StatusToast::new(
            "You have a new contact request from Taylor",
            cx,
            |this, _| {
                this.icon(
                    Icon::new(IconName::Check)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
            },
        );
    }
}
