fn run() {
    thread::spawn(move || {
        loop {
            step();
        }
    });
    let task = || {
        loop {
            work();
        }
    };
    let task = worker.spawn(async move |this, cx| {
        loop {
            check(this, cx);
        }
    });
    fiber::make_fiber_unchecked(self.0, move |store| {
        loop {
            step(store);
        }
    });
}
fn keep() {
    runner(|| -> () {
        loop {
            work();
        }
    });
    let task = || {
        /* wait */
        loop {
            work();
        }
    };
}
