fn init() {
    if ready {
        if run {
            let systems = (
                increment_counter.run_if(every_other_time.and_eager(|| true)), // Run every odd cycle.
                double_counter.run_if(every_other_time.nor_eager(|| false)), // Run every even cycle.
                increment_counter.run_if(every_other_time.xnor(|| true)),    // Run every odd cycle.
                double_counter.run_if(every_other_time.xnor(|| false)), // Run every even cycle.
                increment_counter.run_if(every_other_time.xor(|| false)), // Run every odd cycle.
                double_counter.run_if(every_other_time.xor(|| true)),   // Run every even cycle.
            );
        }
    }
}
