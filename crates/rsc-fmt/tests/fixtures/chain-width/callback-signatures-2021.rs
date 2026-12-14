fn observe() {
    world.resource_scope(
        |world, list_events: Mut<Messages<AssetEvent<SceneListPatch>>>| {
            for event in events {
                world.load(event);
            }
        },
    );
}
fn handle() {
    data.map(
        |(stream_id, topic_id, group_id)| ConsumerGroupInfoResponse {
            stream_id,
            topic_id,
            group_id,
        },
    );
}
fn apply() {
    data.map(
        |global_cluster_settings: Res<GlobalClusterSettings>| -> bool {
            check();
            true
        },
    );
}
fn filter() {
    data.filter_map(
        |(entity, sprite, transform, anchor, pickable, vis, render_layers)| {
            if vis.get() {
                Some(entity)
            } else {
                None
            }
        },
    );
}
fn reply() {
    if yes {
        if yes {
            if yes {
                if yes {
                    if yes {
                        data.map(
                            |(current_connected_application_context, second, third, fourth)| {
                                Reply {
                                    action,
                                    name,
                                    argument,
                                    content,
                                }
                            },
                        );
                    }
                }
            }
        }
    }
}
fn check() {
    data.run_if(
        |global_cluster_settings: Res<GlobalClusterSettings>| -> bool {
            global_cluster_settings.gpu_clustering.is_none()
        },
    );
    data.run_if(|global_cluster_settings: Res<GlobalClusterSettings>| -> bool { true });
}
fn register() {
    if active {
        if ready {
            if open {
                registry.insert(
                    "load",
                    move |mut caller: storage::Context<'_, T>,
                          (items,): (
                        storage::component::List<storage::component::Element<ResourceDescriptor>>,
                    )| {
                        run();
                        finish()
                    },
                );
            }
        }
    }
}
