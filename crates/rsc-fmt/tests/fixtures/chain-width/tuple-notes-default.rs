type Draw = (
    SetItemPipeline, // active
    View,            // view
    MeshView,
    DrawMesh,
);
type Pair = (
    ResolvedConfigurationForTheCurrentWorkspace,
    /* pair */ First,
);
struct Wait {
    pending: Option<(
        u32, // permits
        PendingRequest,
    )>,
}
