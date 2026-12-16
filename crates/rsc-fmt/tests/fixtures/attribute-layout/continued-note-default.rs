#[deprecated(
    note = "The old API is deprecated. Switch to newer methods that report detailed errors for files on disk. \
For more information, read the manual for this crate."
)]
struct Obsolete;
#[deprecated(note = "Use open instead. \
The new interface reports detailed errors when a file cannot be opened.")]
struct Old;
