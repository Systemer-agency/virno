//! Who sees the types of the module: single tax payers (a FOP or a legal entity of the 3rd group),
//! individual entrepreneurs, legal entities on the single tax.

use engine::prelude::*;

/// Visible for single tax payers (FOP or legal entity of the 3rd group).
pub fn for_single_tax() -> Visibility {
    Visibility::any([
        Visibility::fop(),
        Visibility::flag(engine::ProfileFlag::SingleTax1),
        Visibility::flag(engine::ProfileFlag::SingleTax2),
        Visibility::flag(engine::ProfileFlag::SingleTax3),
    ])
}

/// Visible for individual entrepreneurs only.
pub fn for_fop() -> Visibility {
    Visibility::fop()
}

/// Visible for a FOP of groups 1–2 without employees, for the tax holiday and the release for an
/// illness (п. 295.5 ПКУ: «платники єдиного податку першої і другої груп, які не використовують
/// працю найманих осіб»).
pub fn for_fop_groups_1_2_alone() -> Visibility {
    Visibility::all([
        for_fop(),
        Visibility::any([
            Visibility::flag(engine::ProfileFlag::SingleTax1),
            Visibility::flag(engine::ProfileFlag::SingleTax2),
        ]),
        Visibility::flag(engine::ProfileFlag::HasEmployees).not(),
    ])
}

/// Visible for legal entities on the single tax.
pub fn for_legal_single() -> Visibility {
    Visibility::all([
        Visibility::legal_entity(),
        Visibility::flag(engine::ProfileFlag::SingleTax3),
    ])
}

/// 3rd group payers: a FOP of the 3rd group or a legal entity on the single tax (a legal entity can
/// only be in the 3rd group, пп. 3 п. 291.4 ПКУ). They file a quarterly declaration, cumulative
/// from 1 January (п. 294.1, 296.7 ПКУ).
pub fn for_group_3() -> Visibility {
    Visibility::flag(engine::ProfileFlag::SingleTax3)
}

/// A FOP of the 3rd group: the declaration F0103309.
pub fn for_fop_group_3() -> Visibility {
    Visibility::all([for_fop(), for_group_3()])
}

/// A FOP of groups 1–2: the fixed single tax, the annual declaration F0103407 (п. 294.1, 296.2
/// ПКУ).
pub fn for_fop_groups_1_2() -> Visibility {
    Visibility::all([
        for_fop(),
        Visibility::any([
            Visibility::flag(engine::ProfileFlag::SingleTax1),
            Visibility::flag(engine::ProfileFlag::SingleTax2),
        ]),
    ])
}
