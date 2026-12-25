//! The documentation of the file has a row that does not fit into the columns
//! of a comment, so it gets a new row.

/// The first row of this documentation does not fit into the columns of a
/// comment, so it gets a new row. The next row goes on in the last one of these
/// rows.
///
/// # A heading that does not fit into the columns of a comment keeps its row, because it cannot have more than one
///
/// - An item that does not fit into the columns of a comment gets a second row
///   that starts below the text.
/// - An item with a second row.
///
/// 12. An item with a number that does not fit into the columns of a comment
///     also gets a second row there.
///
/// > A quote that does not fit into the columns of a comment gets a second row
/// > that starts with its mark again.
///
/// | A table | that does not fit into the columns of a comment | keeps its rows |
/// | ------- | ----------------------------------------------- | -------------- |
///
/// ```text
/// A row of a code block that does not fit into the columns of a comment keeps its row in each of the two cases.
/// ```
///
/// A row with a link such as https://example.com/index.html keeps its end, also behind the columns of a comment.
///
/// [name]: https://example.com/a/link/definition/that/does/not/fit/into/the/columns/of/a/comment
pub struct A {
    // A comment in front of a field does not fit into the columns of a comment,
    // so it gets a second row there.
    a: u8, // a comment behind a field
    /* A block comment in front of a field */
    b: u8,
}

fn f() {
    // A comment in front of a statement does not fit into the columns of a
    // comment, so it gets a second row there.
    a();
    /* A block comment that does not fit into the columns of a comment gets a
     * second row with a mark in front of it. */
    b(/* an argument */ c);
    match a {
        // A comment in front of an arm does not fit into the columns of a
        // comment, so it gets a second row there.
        1 => {}
        _ => {}
    }

    // The word_that_is_much_longer_than_all_the_other_words_and_that_does_not_fit_into_the_columns_of_a_comment stays.
}
