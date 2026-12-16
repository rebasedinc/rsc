async fn read() {
    if ready {
        Ok(in_tokio(async {
            async_filesystem::HostDescriptor::stat_at(self, fd, path_flags.into(), path).await
        })?
        .into());
        Ok(
            in_tokio(async { async_filesystem::HostDescriptor::metadata_hash(self, fd).await })?
                .into(),
        );
        Ok(in_tokio(async { async_filesystem::HostDescriptor::get_flags(self, fd).await })?.into());
    }
}
