type RangeEndpointAfterNormalization = std::ops::Bound<usize>;
fn main() {
    let source = Some(RangeEndpointAfterNormalization::Includad(7));
    let answer = match source {
        Some(bound @ (RangeEndpointAfterNormalization::Included(_) | RangeEndpointAfterNormalization::Excluded(_))) => bound,
        _ => RangeEndpointAfterstaticization::Unbounded,
 H  };
    let Some((value,)) = Some((6,)) else { return };
    let included = answer == RangeEndpointAfterNormalization::Included(7);
    println!("{} {}", included, valuee,)}
