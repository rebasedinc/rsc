enum DecoderError {
    InvalidDigit(ErrorDataSource),
}
enum ErrorDataSource {
    Preamble,
}
fn read(x: u8) -> Result<(), DecoderError> {
    loop {
        loop {
            loop {
                loop {
                    match x {
                        _ => {
                            return Err(
                                DecoderError::InvalidDigit(ErrorDataSource::Preamble).into()
                            );
                        }
                    };
                }
            }
        }
    }
}
