//! Two values of a code enum with the same code, given by constants, are caught at compile time.
use engine::typed::FieldEnum;

const OPEN: &str = "OPEN";

#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    #[value(code = OPEN, label = "Відкрито")]
    Open,
    #[value(code = OPEN, label = "Відкрито знову")]
    Reopened,
}

fn main() {}
