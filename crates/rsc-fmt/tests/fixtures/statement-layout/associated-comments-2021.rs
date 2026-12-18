trait Store {
    fn read(&self); // Reads the header.
                    // The caller owns the buffer.
    type Item; // Stored value.
               // The buffer owns its storage.
}
impl Store for Cache {
    fn read(&self) {} // No read is necessary.
                      // The header is already in memory.
    type Item = u8;
    // Separate comment.
    // Keep the block indentation.
}
struct Header {
    kind: u8, // Kind
    // Flags
    flags: u8,
}
