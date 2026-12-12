fn f() {
    let mut stream =
        tokio_stream::iter(1..=10).map_while(|x| if x < 4 { Some(x + 3) } else { None });
    self.headers
        .iter()
        .find_map(|(k, v)| if k == name { Some(v) } else { None });
}
