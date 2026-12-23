//! A switch («перемикач») only answers «чи діє на дату» (`in_force`, «ні» when there is no
//! version); it has no reading of a value that could fall back to a number.
use engine::norms::keys::{NormSwitch, def};

const EXEMPTION: NormSwitch = NormSwitch::new(def(
    "esv_exemption",
    "Звільнення від ЄСВ",
    engine::norms::NormKind::Integer,
    None,
));

fn value(ctx: &engine::ReadCtx<'_>, date: engine::kernel::Date) -> engine::Result<String> {
    EXEMPTION.on(ctx, date)
}

fn main() {
    let _ = value;
}
