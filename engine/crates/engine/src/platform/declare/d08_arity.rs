//! D08: a point of one contribution has at most one. Without the check the methods of print and of
//! the demo data, the rule of the currency of a document and the standard chart would be silently
//! set by the last registration. A second contribution is an error of `build`, and the first stays.
//! Points apply this check to a second contribution to a point `One` or `Optional`
//! (`ModuleBuilder::contribute`), and to a second provider of a port.

use super::{Check, Mode, State, push};
use crate::app::AppBuilder;

/// A second contribution is an error of `build`.
pub(crate) const MODE: Mode = Mode::Error;

/// Claims the point `name` for the module being registered; `false` with a finding when a
/// module has contributed to it already.
pub(crate) fn claim(b: &mut AppBuilder, name: &str) -> bool {
    let module = b.current_module.clone();
    let claims = &mut b.slot_mut::<State>().claims;
    let first = match claims.get(&("contribution", name.to_string())) {
        Some(first) => first.clone(),
        None => {
            claims.insert(("contribution", name.to_string()), module);
            return true;
        }
    };
    push(
        b,
        Check::D08,
        MODE,
        format!("point:{name}"),
        format!("точка «{name}» має лише один внесок, а внесли «{first}» і «{module}»"),
    );
    false
}
