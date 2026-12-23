use std::mem::size_of;
struct Query;
struct Data<const N: usize>;
impl Query {
    fn query<T>(&self) -> usize {
        size_of::<T>()
    }
}
mod sizes {
    pub const READ_BUFFER_HEADER_SIZE: usize = 4;
}
struct Buffer<const N: usize>;
impl<const N: usize> Buffer<N> {
    fn length() -> usize {
        N
    }
}
fn report(value: usize, label: &str) -> usize {
    value + label.len()
}
fn visit(pending_component_values: &[Option<usize>]) -> impl Iterator<Item = usize> + '_ {
    (0..3).filter_map(
        move |index| match pending_component_values.get(index).copied().flatten() {
            Some(value) => Some(value + index),
            None => None,
        },
    )
}
fn main() {
    let world = Query;
    let query_size = world.query::<(
        Option<&'static mut Data<0>>,
        Option<&'static mut Data<1>>,
        Option<&'static mut Data<2>>,
        Option<&'static mut Data<3>>,
    )>();
    let bytes = [10u8, 20, 30, 40, 50, 60];
    let header: &[u8; sizes::READ_BUFFER_HEADER_SIZE] = bytes[..sizes::READ_BUFFER_HEADER_SIZE]
        .try_into()
        .expect("the buffer contains the required header bytes");
    let length = Buffer::<{ sizes::READ_BUFFER_HEADER_SIZE }>::length();
    let result = Some(3).map(|value| {
        report(
            value,
            "The label is deliberately long enough to put both arguments on separate lines.",
        )
    });
    let parsed = "495"
        .parse::<usize>()
        .map_err(|err| format!("could not parse a complete decimal field from the header: {err}"));
    let pending_component_values = [Some(3usize), None, Some(7)];
    let selected = pending_component_values
        .iter()
        .enumerate()
        .filter_map(move |(index, entry)| match entry {
            Some(value) => Some(value + index),
            None => None,
        });
    let visited = visit(&pending_component_values);
    println!("{} {}", selected.sum::<usize>(), visited.sum::<usize>());
    if parsed.is_ok() {
        let expected =
            "The diagnostic includes the original receiver and identifies each missing field here"
                .to_string()
                + ": "
                + "name";
        let retained =
            "The diagnostic includes the complete original receiver and identifies each missing field in the response"
                .to_string()
                + ": "
                + "name";
        println!("{} {}", expected.len(), retained.len());
    }
    let detail = Some(11).map(|value| {
        format!(
            "the formatted closure includes a runtime value at the end of the diagnostic: {}",
            value
        )
    });
    println!("{}", detail.unwrap().len());
    println!("{query_size} {header:?} {length} {result:?} {parsed:?}");
}
