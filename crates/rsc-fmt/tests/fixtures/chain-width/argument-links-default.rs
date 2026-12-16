fn check() {
    assert!(
        atlas_texture
            .asset_usage
            .contains(RenderAssetUsages::MAIN_WORLD),
        "texture must be available in the main world"
    );
    warn!(
        "required adapter flags are missing: {:?}",
        DefaultBackgroundMotionVectorsPlugin::required_downlevel_flags()
            .difference(downlevel_flags)
    );
}
