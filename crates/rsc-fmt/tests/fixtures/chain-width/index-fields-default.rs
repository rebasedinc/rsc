fn log() {
    assert_eq!(
        connections[new_index.0].host, "host-b.example",
        "returned index should point at the newly created host"
    );
    println!(
        "animation graph node {} has weight {}",
        clip_node.text, animation_weights.weights[clip_node.index]
    );
    println!(
        "animation graph node {} has weight {}",
        clip_node.text,
        animation_weights.weights[clip_node.index + 1]
    );
    println!(
        "animation graph node {} has weight {}",
        clip_node.text,
        animation_weights.weights[clip_node.index()]
    );
}
