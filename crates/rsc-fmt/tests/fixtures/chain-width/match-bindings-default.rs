fn example() {
    if active {
        let gc_ref =
            match self.alloc_raw(VMGcHeader::externref(), Layout::new::<VMDrcExternRef>())? {
                Err(n) => return Ok(Err(n)),
                Ok(gc_ref) => gc_ref,
            };
        let dynamic =
            match StaticMetadata::read(source, fetch.path(), resource.subdirectory).await? {
                Some(metadata) => metadata,
                None => return,
            };
        let safe_area_observer =
            match web_sys::ResizeObserver::new(safe_area_observer_closure.as_ref().unchecked_ref())
            {
                Ok(observer) => observer,
                Err(_) => return,
            };
        let project_status: PypiProjectStatus =
            match rkyv::deserialize::<PypiProjectStatus, rkyv::rancor::Error>(
                archive.project_status(),
            ) {
                Ok(project_status) => project_status,
                Err(err) => return,
            };
        let other = match lookup(id) {
            Some(value) => value,
            None => return,
        };
    }
}
fn check() {
    if active {
        let (code_ptr, callee_vmctx) = match self.check_and_load_code_and_callee_vmctx(
            table_index,
            ty_index,
            callee,
            false,
        )? {
            Some(pair) => pair,
            None => return Ok(None),
        };
        let raw_tasks = match parse_json_with_comments::<Vec<serde_json::Value>>(
            raw_tasks_json.unwrap_or("[]"),
        ) {
            Ok(tasks) => tasks,
            Err(_) => return,
        };
        let raw_tasks = match parse_json_with_comments::<Vec<serde_json::Value>>(
            raw_tasks_json.unwrap_or(""),
        ) {
            Ok(tasks) => tasks,
            Err(_) => return,
        };
    }
    let result = match Metadata::read(
        source,
        fetch.path(),
        aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa,
    )
    .await?
    {
        Some(row) => fetch(row),
        None => load(),
    };
}
fn pipeline() {
    let selected_render_pipeline_query_set = match contents
        .map(|v| v.try_into::<SerializedRenderPipelineQueryDescriptors>(&mut *store))
    {
        None => fallback,
        Some(v) => v,
    };
    let selected_render_pipeline_query_set =
        match contents.fetch_values::<RegisteredRenderPipelineQueryDescriptorsWithMetadata>(source)
        {
            None => fallback,
            Some(v) => v,
        };
    let selected_render_pipeline_query_set = match contents_fetch_values::<
        UnregisteredRenderPipelineQueryDescriptorsWithMetadata,
    >(source)
    {
        None => fallback,
        Some(v) => v,
    };
}
