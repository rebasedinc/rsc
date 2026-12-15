fn normalize() {
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    let clamped = if !(float < 1.0) { 1.0 } else { float.max(0.0) };
    for handle in handles {
        #[allow(unused_variables)]
        let Some(handle) = handle
        else {
            continue;
        };
        #[allow(unused_variables)]
        let Some(entry) = table.get(index) else {
            continue;
        };
        let Some(value) = item else {
            continue;
        };
    }
}
