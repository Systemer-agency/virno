//! `retail.markup_formula` (Т10 `StepRecompute`): a dry run of the closing of a closed month, on
//! the same data, reproduces the markup of the goods sold that the closing step `retail.markup`
//! (42) wrote off in that month.
//!
//! **Basis.** НП(С)БО 9 «Запаси» п. 22: the cost of the goods sold at sale prices is their sale
//! value less the markup of the goods sold, which is the sale value of the goods sold times the
//! average percentage of the markup:
//!
//! ```text
//! ТН проданих = (ТНп + ТНн) × Р / (Р + Зк),   Р + Зк = Зп + Н
//! ```
//!
//! (ТНп is the markup on the goods on hand at the beginning of the month, ТНн the markup of the
//! receipts, Р the sale value of the goods sold, Зк that of the goods on hand at the end, and Зп +
//! Н the goods on hand at the beginning plus the receipts at sale prices.) The step computes the
//! formula from 282 and 285 of the month (`crate::queries::month_markup`, `crate::domain::markup`).
//! The rule shows that the entries of a closed month still follow that formula on the data the
//! month was closed with: a step that reads the current date, a later month or a table outside the
//! fingerprint of the month would give other entries.
//!
//! The violation case is the Rust test of the template (`engine::closing::recompute`): the public
//! API cannot make a step read outside the fingerprint.

use engine::closing::StepRecompute;
use engine::{Basis, Cost, Gate, Level, Outcome, RuleMeta};

use crate::closing::MARKUP_STEP;

/// Code of the rule.
pub const CODE: &str = "retail.markup_formula";

/// See the module documentation.
pub const MARKUP_FORMULA: StepRecompute = StepRecompute {
    code: CODE,
    label: "Списана націнка проданих товарів закритого місяця відтворюється повторним розрахунком кроку «Розрахунок і списання торгової націнки» (середній відсоток торгової націнки)",
    norm: "НП(С)БО 9 «Запаси», п. 22 (собівартість реалізованих товарів у цінах продажу — продажна вартість за вирахуванням торгової націнки, визначеної середнім відсотком); Інструкція № 291, субрах. 282, 285",
    steps: &[MARKUP_STEP],
    meta: |m: RuleMeta| {
        m.norm(Basis::verified("НП(С)БО 9 «Запаси»", "п. 22", 2023, 1, 1))
            .also(Basis::verified(
                "Інструкція № 291",
                "субрах. 282, 285",
                2025,
                12,
                23,
            ))
            .area("retail")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since("0.8.0")
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[engine::closing::MONTH_CLOSING])
            .violation_test(engine::closing::recompute::VIOLATION_TEST)
    },
};
