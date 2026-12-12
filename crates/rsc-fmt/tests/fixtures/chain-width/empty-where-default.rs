struct Data<T>
where
    T: Clone, {}
enum Mode<T>
where
    T: Copy, {}
struct Tagged<T>
where
    T: Send, {
    // note
}
