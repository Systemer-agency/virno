//! The Дія Сіті kind of activity on the core income items: a royalty on 719 (пп. 14.1.225 ПКУ) is
//! part of a resident's total income and, by the kind of activity under ч. 4 ст. 5 Закону
//! № 1667-IX, of the qualified income (`crate::payroll::queries::diia::qualified`).

use engine::core_catalogs::IncomeItem;
use engine::extension::{Extension, Of};
use engine::typed::NoTables;

use crate::payroll::queries::diia::qualified::DiiaActivityOfIncomeItem;

/// «Дія Сіті: роялті від виду діяльності» at the end of an income item card.
impl Extension for DiiaActivityOfIncomeItem {
    type On = Of<IncomeItem>;
    type Fields = Self;
    type Tables = NoTables;
}
