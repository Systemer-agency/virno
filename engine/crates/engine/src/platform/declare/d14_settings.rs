//! D14: a setting of the program is declared completely. It has its code `<space>.<name>`, a label,
//! a description that says what it affects, and either a default within its bounds (a number) or
//! two or more variants with the default among them (a choice). The unit, the default and the
//! bounds are arguments of the constructor of its key (`engine::settings::Setting`), so a setting
//! without them does not compile; this check rejects what the type cannot: an empty text, a default
//! outside the bounds, a list of only one variant. An agent reads the description in
//! `settings.list` and `api.module`, so it is always there.
//!
//! Every finding is an error of `build`: the kind is new and has no old declarations. The core and
//! the crates of the platform are checked too, because the description is for whoever reads the
//! setting.

use super::{Check, Finding, Mode, finding};
use crate::app::AppBuilder;

/// A setting declared incompletely fails `build`.
pub(crate) const MODE: Mode = Mode::Error;

pub(crate) fn check(b: &AppBuilder, out: &mut Vec<Finding>) {
    for (d, module) in b.hooks.setting_defs.iter().zip(&b.hooks.setting_owners) {
        for problem in d.declaration_problems() {
            out.push(finding(
                Check::D14,
                MODE,
                module,
                format!("setting:{}", d.code),
                format!("налаштування програми «{}»: {problem}", d.code),
            ));
        }
    }
}
