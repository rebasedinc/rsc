fn validate(ready: bool, full: bool) -> Result<(), String> {
    if ready {
        if full {
            return Err(String::from(
                "the request exceeds the configured maximum connection count",
            )
            .into());
        }
    }
    Ok(())
}
fn main() {
    println!("{:?}", validate(true, true));
}
