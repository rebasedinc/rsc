trait Check<T> { fn check(&self, value: T) -> bool; }
impl<'a> dyn Check<u8> + 'a { fn accepts(&self) -> bool { self.check(1) } }
type Nested<T> = Option<Result<Vec<T>, ()>>;
