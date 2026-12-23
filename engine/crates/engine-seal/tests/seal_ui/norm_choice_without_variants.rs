//! A choice («варіант») is over an enumeration that declares its variants (`NormVariants`): a code
//! outside them is rejected when written, and the reader matches the variants exhaustively, so a
//! choice over a type without its variants does not compile.
use engine::norms::keys::{NormChoice, def};

#[derive(Clone, Copy)]
enum Regime {
    General,
}

const REGIME: NormChoice<Regime> = NormChoice::new(def(
    "regime",
    "Режим",
    engine::norms::NormKind::Code,
    None,
));

fn main() {
    let _ = Regime::General;
}
