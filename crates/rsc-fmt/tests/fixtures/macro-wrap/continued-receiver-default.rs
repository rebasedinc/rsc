fn main() -> Result<()> {
    match command {
        "--help" => {
            writeln!(
                &mut std::io::stderr(),
                "uv_build contains only the PEP 517 build backend for uv and can't be used on the CLI. \
                Use `uv build` or another build frontend instead."
            )?;
            writeln!(
                &mut std::io::stderr(),
                "uv_build contains only the PEP 517 build backend for uv and can't be used on the CLI. \
                Use `uv build` or another build frontend instead."
            )
            .context("stdout is closed")?;
        }
        _ => {}
    }
    Ok(())
}
