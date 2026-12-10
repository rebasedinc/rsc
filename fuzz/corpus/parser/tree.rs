pub fn f<'a, T: Iterator>(x: &'a mut T) where T::Item: Copy {
    if let Some(y) = x.next() && y != 0 { m!({ [a+b] }); }
}
