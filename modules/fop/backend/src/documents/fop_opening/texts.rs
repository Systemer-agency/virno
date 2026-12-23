//! The texts of «Вступні дані єдиного податку» by payer. A legal entity on the single tax sees its
//! declaration J0103509 and the double rate of п. 293.5 ПКУ, a ФОП of the 3rd group F0103309 and
//! the rate of 15 % (п. 293.4 ПКУ), a ФОП of groups 1–2 the limit of its group. The row numbers and
//! codes of the forms are those of the form's description ([`DeclarationBlank`]), never a literal;
//! the wizard of a new organization takes the same conditions against its draft
//! (`FieldMeta::wordings`).

use engine::meta::FieldMeta;

use crate::model::declaration_rows::{
    DeclarationBlank, FopDeclarationForm, LegalDeclarationForm, carried_hint,
};
use crate::model::visibility::{
    for_fop_group_3, for_fop_groups_1_2, for_group_3, for_legal_single,
};

/// The hint of an amount carried from the last declaration before the start, on the form `B`.
fn carried<B: DeclarationBlank>(what: &str, tax: bool) -> String {
    if tax {
        carried_hint::<B>(what, B::TAX_ACCRUED, B::TAX_PREVIOUS)
    } else {
        carried_hint::<B>(what, B::LEVY_ACCRUED, B::LEVY_PREVIOUS)
    }
}

/// «ЄП за попередній звітний період»: names the row in the form of the payer.
pub(super) fn single_tax(f: FieldMeta) -> FieldMeta {
    let legal = carried::<LegalDeclarationForm>("Єдиний податок", true);
    let fop = carried::<FopDeclarationForm>("Єдиний податок", true);
    f.worded(for_legal_single(), None, Some(&legal))
        .worded(for_fop_group_3(), None, Some(&fop))
        // Groups 1–2 file the annual declaration: no previous reporting period (п. 294.1 ПКУ).
        .applies(for_group_3())
}

/// «ВЗ за попередній звітний період»: names the row in the form of the payer.
pub(super) fn military_levy(f: FieldMeta) -> FieldMeta {
    let legal = carried::<LegalDeclarationForm>("Військовий збір", false);
    let fop = carried::<FopDeclarationForm>("Військовий збір", false);
    f.worded(for_legal_single(), None, Some(&legal))
        .worded(for_fop_group_3(), None, Some(&fop))
        .applies(for_group_3())
}

/// The income of a quarter at the rate of the group: the book of income of a ФОП (п. 296.1
/// ПКУ), the accounting data of a legal entity (ст. 292 ПКУ).
pub(super) fn income(f: FieldMeta) -> FieldMeta {
    f.worded(
        for_legal_single(),
        Some("Ставка групи"),
        Some(
            "Дохід кварталу за ставкою 3 % або 5 % за даними бухгалтерського обліку, грн (ст. 292, п. 293.3 ПКУ)",
        ),
    )
    .worded(
        for_fop_group_3(),
        Some("Ставка групи"),
        Some("Дохід кварталу за ставкою 3 % або 5 % з книги обліку доходів, грн (п. 293.3 ПКУ)"),
    )
    .worded(
        for_fop_groups_1_2(),
        Some("Дохід"),
        Some("Дохід кварталу в межах ліміту групи з книги обліку доходів, грн (п. 291.4 ПКУ)"),
    )
}

/// Income of a quarter at the higher rate: the double rate of a legal entity (п. 293.5 ПКУ: the
/// rates of п. 293.3 doubled, 10 % for 5 %, 6 % for 3 %), 15 % for a ФОП (п. 293.4 ПКУ).
pub(super) fn income_excess(f: FieldMeta) -> FieldMeta {
    f.worded(
        for_legal_single(),
        Some("Подвійна ставка"),
        Some(
            "Дохід кварталу за подвійною ставкою, грн: подвійний розмір ставок п. 293.3 ПКУ — 10 % для ставки 5 %, 6 % для ставки 3 % (п. 293.5 ПКУ)",
        ),
    )
    .worded(
        for_fop_group_3(),
        Some("Ставка 15 %"),
        Some(
            "Дохід кварталу за ставкою 15 %, грн: понад ліміт або з порушенням умов групи (п. 293.4 ПКУ)",
        ),
    )
    .worded(
        for_fop_groups_1_2(),
        Some("Понад ліміт"),
        Some("Дохід кварталу понад ліміт групи, грн: оподатковується за ставкою 15 % (п. 293.4 ПКУ)"),
    )
}
