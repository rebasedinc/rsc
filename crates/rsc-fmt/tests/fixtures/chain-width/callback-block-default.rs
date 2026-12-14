fn take() {
    self.local_queue
        .with_mut(|ptr| std::mem::take(unsafe { &mut (*ptr) }));
    self.jobs.map(|ptr| take(unsafe { &mut (*ptr) }));
}
