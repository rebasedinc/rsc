fn measure() {
    if ready {
        if ready {
            if ready {
                let res = self
                    .0
                    .fetch_update(AcqRel, Acquire, |tokens| tokens.checked_sub(1));
                let res = self.fetch_update(AcqRel, Acquire, |tokens| tokens.checked_sub(1));
                let val = self.0.take(AcqRel, Acquire, |tokens| tokens.checked_sub(1));
                let val = self
                    .0
                    .check(AcqRel, Acquire, |tokens| tokens.checked_sub(1));
            }
        }
    }
}
