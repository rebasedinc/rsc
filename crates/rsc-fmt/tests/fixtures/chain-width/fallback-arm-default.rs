fn produce() {
    Err(match code {
        "failed" => {
            crate::Error::Settings({
                #[allow(unused_mut)]
                let mut tmp = {
                    #[allow(unused_mut)]
                let mut output = crate::api::requests::validation::IncompleteConnectionSettingsBuilder::default();
                    output
                };
                tmp
            })
        }
        _ => other,
    })
}
