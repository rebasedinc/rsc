fn open() {
    let fence: Handle<WorldAsset> = load_asset!(
        GltfAssetLabel::Scene(0).from_asset(format!("{base_url}/city-kit-suburban/fence.glb"))
    );
    warn!(
        "Adapter flags are missing: {:?}",
        DefaultBackgroundMotionVectorsPlugin::required_downlevel_flags()
            .difference(downlevel_flags)
    );
}
