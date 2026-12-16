fn update() {
    Ok(
        language_server::Entity::update(language_server::ActiveModel {
            project_id: ActiveValue::unchanged(project_id),
            capabilities: ActiveValue::set(new_capabilities),
            ..Default::default()
        })
        .exec(&tx)
        .await?,
    )
}
