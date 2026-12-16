fn group() {
    commands.spawn((
        Mesh3d(
            meshes.add(
                // Build the tangent vectors.
                Mesh::from(Cuboid::default())
                    .with_generated_tangents()
                    .unwrap(),
            ),
        ),
        MeshMaterial3d(material.clone()),
        Spin { speed: 0.3 },
    ));
    Ok((res, async move {
        let Some(conn) = conn.take() else {
            // Already closed.
            return Ok(());
        };
        conn.await
    }))
}
