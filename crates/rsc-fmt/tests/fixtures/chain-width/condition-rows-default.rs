fn f() {
    if ready {
        for item in items {
            let (text, start) =
                if query != BoundaryQuery::Previous && offset == chunk.start && offset > 0 {
                    let following_length =
                        following.encode_utf8(&mut bridge[previous_length..]).len();
                    (following_length, offset)
                } else {
                    (chunk.text, chunk.start)
                };
        }
    }
}
