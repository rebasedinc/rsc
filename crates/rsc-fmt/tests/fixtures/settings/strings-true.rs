//! Strings that need new rows.

const TEXT: &str = "A text that does not fit into the columns of a row gets a second row, and a \
                    mark joins the two rows.";
const HELP: &str = "\
Usage: name [OPTIONS]
  --option    A row of the text that does not fit into the columns of a row gets a second row, as \
                    the others do
";
static JOINED: &str = "A text with a mark at the end of a row that fits";
const NAMES: &str = "a_first_name,another_name,a_third_name,the_fourth_name,the_fifth_name,\
                     the_sixth_name,the_last_name";
const PATH: &str = "a_first_module::another_module::a_third_module,\
                    the_fourth_module::the_fifth_module::the_sixth_module";
const WIDE: &str = "第一个文本不适合行的列，第二个文本不适合行的列，第三个文本不适合行的列，\
                    第四个文本不适合行的列。";
const RAW: &str = r"A raw text that does not fit into the columns of a row keeps its row, because no mark can join it.";

#[derive(Debug)]
#[deprecated(
    since = "1.0.0",
    note = "A note that does not fit into the columns of a row gets a second row, too"
)]
enum Error {
    #[error(
        "A text in an attribute that does not fit into the columns of a row gets a second row, \
         and so on"
    )]
    A,
}

fn f(a: &str) -> Result<(), Error> {
    call(
        "A text in a call that does not fit into the columns of a row gets a second row at the \
         same column",
    );
    println!(
        "A text in a macro with an argument {} that does not fit into the columns of a row",
        argument
    );
    assert!(
        a.is_empty(),
        "A text behind another argument that does not fit into the columns of a row {a}"
    );
    let value = b.expect(
        "A text in a method call that does not fit into the columns of a row gets a second row",
    );
    let value = first
        .second(argument)
        .third()
        .fourth("A text at the end of a chain that does not fit into its row");
    match a {
        "a" => {
            "A text in the arm of a match that does not fit into the columns of a row gets a \
             second row"
        }
        _ => {
            "\"quoted\" text\twith escapes that does not fit into the columns of a row\nand that \
             goes on behind it"
        }
    };
    let record = Record {
        name: "A text in a field that does not fit into the columns of a row gets a second row",
    };
    Err("A text in a return value that does not fit into the columns of a row gets a second row, \
         as well")
}
