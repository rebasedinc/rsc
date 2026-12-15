fn fold_items() {
    fold(|item| Some(Tree::Leaf(item)), |e| match e {});
    fold(
        |item| Some(Tree::Leaf(item)),
        |e| match e {
            Some(x) => x,
            None => 0,
        },
    );
    a.iter().fold(
        |item| item,
        |e| match e {
            Some(x) => x,
            None => 0,
        },
    );
    transform_derivation_tree(
        derivation_tree,
        |external| Some(DerivationTree::External(external)),
        |metadata, cause1, cause2| match (cause1, cause2) {
            (Some(cause), None) => Some(cause),
            _ => None,
        },
    );
}
