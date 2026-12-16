impl C {
    fn call(
        &mut self,
        do_refresh: impl FnOnce(
                WeakEntity<Self>,
                &mut AsyncApp,
            ) -> Task<Result<Option<(EditPredictionResult, EntityId)>>>
            + 'static,
    ) {
    }
}
