async fn release() {
    if connected {
        bridge::IntoResult::into_component_result(
            RemoteResourceStore::<T>::release(accessor, component::Resource::new_own(handle)).await,
        );
        bridge::IntoResult::into_component_result(
            RemoteResourceStore::<T>::release(accessor, component::Resource::new_own(item_id))
                .await,
        );
        bridge::IntoResult::into_component_result(
            RemoteResourceStore::<T>::release(
                accessor,
                component::Resource::new_own(remote_handle),
            )
            .await,
        );
        bridge::IntoResult::into_component_result(
            RemoteResourceStore::<T>::release(
                accessor,
                component::Resource::new_own(local_resource),
            )
            .await,
        );
    }
}
async fn finish() {
    if connected {
        Ok(
            RemoteResourceStore::<T>::release(
                accessor,
                component::Resource::new_own(remote_handle),
            )
            .await,
        )
    } else {
        Ok(RemoteResourceStore::<T>::release(
            accessor,
            component::Resource::new_own(request_handle),
        )
        .await)
    }
}
fn state() {
    if connected {
        Ok(
            RemoteResourceStore::<T>::release(
                accessor,
                component::Resource::new_own(remote_handle),
            )
            .state,
        )
    } else {
        Err(reason)
    }
}
