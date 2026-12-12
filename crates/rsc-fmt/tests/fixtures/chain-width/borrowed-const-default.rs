fn f() {
    unsafe { FilteredEntityRef::new(self.cell, const { &Access::new_read_all() }) }
}
