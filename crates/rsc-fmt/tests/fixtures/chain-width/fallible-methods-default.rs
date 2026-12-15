fn f0() {
    if guard {
        if guard {
            if guard {
                let variant =
                    e.variants.iter().find(|v| v.name.0 == variant.0).ok_or(
                        self.error(format!("unknown variant {variant}", variant = variant.0)),
                    )?;
            }
        }
    }
}
fn f1() {
    if guard {
        if guard {
            if guard {
                if guard {
                    let term_id =
                        termenv
                            .get_term_by_name(tyenv, &full_name)
                            .ok_or(format_err!(
                                "could not find variant term {name}",
                                name = full_name.0
                            ))?;
                }
            }
        }
    }
}
fn f2() {
    let validated_variant_for_current_source = source.terms.check().name().ok_or(error(
        format!("unknown variant {variant}", variant = variant.0),
    ))?;
}
fn f3() {
    let validated_variant_for_source_with_full_name_id = source.terms.check().name().ok_or(
        error(format!("unknown variant {variant}", variant = variant.0)),
    )?;
}
fn f4() {
    let reply = frame
        .encode(aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa)
        .context(format!(
            "Could not load configuration for {}",
            file_path.display()
        ))?;
}
