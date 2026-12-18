fn verify() {
    load_asset!(
        Asset::Primitive {
            mesh: 0,
            primitive: 0,
        }
        .from_asset(format!("{base_url}/city-kit-commercial/building-{t}.glb"))
    );
    load_asset(
        Asset::Primitive {
            mesh: 0,
            primitive: 0,
        }
        .from_asset(path),
    );
    load_asset!(Asset::Primitive { mesh: 0 }.from_asset(path));
}
