fn anchors() {
    matched_pair_anchors.push(Some((
        snapshot.anchor_before(open),
        snapshot.anchor_before(close),
    )));
    matched_pair_anchors.push(Some((
        snapshot.anchor_before(start),
        snapshot.anchor_after(end),
    )));
    matched_pair_anchors.push(Some((snapshot.start(), snapshot.end())));
}
