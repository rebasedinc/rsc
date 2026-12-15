fn operations() {
    if active {
        let events = define_load("xxxxxxxxxxxx", 8, dst, &rd, |rd, mem, flags| Inst::ULoad8 {
            rd,
            mem,
            flags,
        })?;
        let events = define_load("xxxxxxxxxxxxx", 8, dst, &rd, |rd, mem, flags| {
            Inst::ULoad8 { rd, mem, flags }
        })?;
        let events = define_load(
            "xxxxxxxxxxxxxxxxxxxxxxxxx",
            8,
            dst,
            &rd,
            |rd, mem, flags| Inst::ULoad8 { rd, mem, flags },
        )?;
    }
}
