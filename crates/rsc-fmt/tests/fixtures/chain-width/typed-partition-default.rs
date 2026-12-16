fn example() {
    if ready {
        let (mut columnar_selections, new_selections_to_columnarize) =
            all_selections
                .into_iter()
                .partition::<Vec<_>, _>(|selection| columnar_selection_ids.contains(&selection.id));
    }
}
