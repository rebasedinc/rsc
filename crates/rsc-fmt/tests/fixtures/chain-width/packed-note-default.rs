fn trailing() {
    apply(
        first, second, third, fourth, /* reserved for future use */
    );
    apply(first, second, third, fourth /* short */);
    walk(
        input, &mut tree, &tempdir, None, /* the relative path starts empty */
    )?;
    apply(first, second, third, fourth);
}
