fn check() {
    cx.read_from_clipboard()
        .is_some_and(|item| match previous_entry_in_the_current_selection {
            Some(x) => x,
            None => false,
        });
    cx.read_from_clipboard().is_some_and(|item| {
        match previous_entry_in_the_current_document_selection {
            Some(x) => x,
            None => false,
        }
    });
    cx.read_from_clipboard().is_some_and(
        |item| match previous_entry_in_the_current_selection_list {
            Some(x) => x,
            None => false,
        },
    );
    let visible =
        cx.read_from_clipboard()
            .is_some_and(|item| match selected_item_in_the_current_document {
                Some(x) => x,
                None => false,
            });
    let take = |entry: &mut Option<EntryHandle>,
                selected: Option<&mut SelectedItemWithLongName<Source>>| {
        match source {
            Kind::A => entry.take().unwrap(),
            Kind::B => selected.unwrap(),
        }
    };
    let (active, missing): (Vec<Requirement>, Vec<PendingRequirement<VerbatimParsedUrl>>) = spec
        .requirements
        .into_iter()
        .partition_map(|entry| match entry.requirement {
            Requirement::Named(value) => Either::Left(value),
            Requirement::Unnamed(value) => Either::Right(value),
        });
}
