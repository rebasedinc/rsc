fn mapping() {
    Some(
        resolve_address(self.engine().address())?
            .map(|(offset, file_pos)| (offset as usize, file_pos.file_offset())),
    );
}
