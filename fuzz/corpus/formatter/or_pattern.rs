type RangeEndpointAfterNormalization = std::ops::Bound<usize>;
fn main() {
    let source = Some(RangeEndpointAfterNormalization::Included(7));
    let answer = match source {
        Some(bound @ (RangeEndpointAfterNormalization::Included(_) | RangeEndpointAfterNormalization::Excluded(_))) => bound,
        _ => RangeEndpointAfterNormalization::Unbounded,
    };
    let Some((value,)) = Some((7,)) else { return };
    let included = answer == RangeEndpointAfterNormalization::Included(7);
    println!("{} {}", included, value);
}
