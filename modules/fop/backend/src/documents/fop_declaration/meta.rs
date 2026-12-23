//! The fields, tables and the form command of the declaration: one description for both types, the
//! form and the labels of the payable rows follow `legal`.

use engine::prelude::*;
use engine::typed::{FieldSet, TableId};

use super::model::{
    DeclDocType, DeclForm, DeclarationHeader, DeclarationTables, DeclarationTotals,
};
use super::{DeclarationDoc, FILL_COMMAND};
use crate::model::declaration_rows::{DeclarationBlank, FopDeclarationForm, LegalDeclarationForm};
use crate::model::visibility::{for_fop, for_legal_single};

/// The types of a declaration ([`DeclDocType`]).
pub const DOC_TYPES: &[(&str, &str)] = DeclDocType::OPTIONS;

/// The type's place in the menu, registered with it as `Menu::place`; `legal` selects the
/// declaration of a legal entity.
pub(super) fn placement(legal: bool) -> Placement {
    if legal {
        Placement::new("reporting", "regulatory", 41)
            .label("Декларація платника єдиного податку (юридична особа)")
            .visible(for_legal_single())
    } else {
        Placement::new("reporting", "regulatory", 40)
            .label("Декларація платника єдиного податку")
            .visible(for_fop())
    }
}

/// The metadata of the type: J0103509 of a legal entity if `legal`, otherwise F0103309 / F0103407
/// of a FOP.
pub(super) fn meta(legal: bool) -> DocumentTypeMeta {
    let (label, plural, prefix, forms) = if legal {
        (
            "Декларація платника єдиного податку третьої групи (юридичної особи)",
            "Декларації платника ЄП (юридичної особи)",
            "ДЮ-",
            forms_of(true),
        )
    } else {
        (
            "Декларація платника єдиного податку — ФОП",
            "Декларації платника ЄП (ФОП)",
            "ДЄ-",
            forms_of(false),
        )
    };
    // The payable rows depend on the form: ЄП ряд. 12 and ВЗ ряд. 21 on J0103509, 14 і 25 on
    // F0103309. On J0103509 the КВЕД are in розд. I ряд. 4.
    let texts = if legal {
        Texts::of::<LegalDeclarationForm>(
            "Види діяльності (КВЕД, розд. I ряд. 4)",
            "Рядки декларації — з даних бухгалтерського обліку доходів, податкового статусу і ставок року",
            "Рахується під час запису з даних обліку доходів, статусу платника і ставок року",
        )
    } else {
        Texts::of::<FopDeclarationForm>(
            "Види діяльності, за якими отримано дохід (ряд. 10)",
            "Рядки декларації — з книги обліку доходів, статусу і розрахунку ЄСВ",
            "Рахується під час запису з книги обліку доходів, статусу платника і ставок року",
        )
    };
    let h = DeclarationHeader::F;
    let mut fields = DeclarationHeader::field_metas();
    // J0103509 has no marks 8.1 «припинення» / 8.2 «перехід на сплату інших податків»; they are of
    // the ФОП form.
    if legal {
        fields.retain(|f| f.name != h.termination.name() && f.name != h.to_general.name());
    }
    for f in &mut fields {
        if f.name == h.form.name() {
            f.enum_values =
                FieldMeta::enumeration(h.form.name(), h.form.label(), &forms).enum_values;
        } else if f.name == h.payable.name() {
            f.label.clone_from(&texts.payable);
            f.hint = Some(texts.payable_hint.to_string());
        } else if f.name == h.military_levy.name() {
            f.label.clone_from(&texts.levy);
        }
    }
    let t = DeclarationTables::F;
    let mut meta = DocumentTypeMeta::of(DeclarationDoc { legal }.code(), label, plural)
        .number_prefix(prefix)
        .command(
            DocumentCommand::new(FILL_COMMAND, "Заповнити за даними обліку")
                .hint(texts.fill_hint)
                .needs(&[h.year.name(), h.period_type.name()]),
        )
        .fields(fields)
        .totals_of::<DeclarationTotals>()
        .table_of(t.rows, t.rows.label());
    // The rows are filled from the КВЕД of the period's income. The accountant adds a row by
    // picking a КВЕД (an activity carried on without income yet) or marks one «Не включати»; both
    // survive «Заповнити за даними обліку».
    meta = meta.table_of(t.kveds, texts.kveds);
    // Annex 1 «ЄСВ за себе» is only in the ФОП declaration.
    if legal {
        meta
    } else {
        meta.table_of(t.esv_annex, label_of(t.esv_annex))
    }
}

/// The type's texts that depend on its form.
struct Texts {
    payable: String,
    levy: String,
    kveds: &'static str,
    fill_hint: &'static str,
    payable_hint: &'static str,
}

impl Texts {
    /// The labels of the payable rows, with their numbers on the form `B`.
    fn of<B: DeclarationBlank>(
        kveds: &'static str,
        fill_hint: &'static str,
        payable_hint: &'static str,
    ) -> Self {
        Texts {
            payable: format!("До сплати (ряд. {})", B::TAX_PAYABLE.printed()),
            levy: format!("ВЗ до сплати (ряд. {})", B::LEVY_PAYABLE.printed()),
            kveds,
            fill_hint,
            payable_hint,
        }
    }
}

/// The label of a table as its structure gives it.
fn label_of<T>(t: TableId<T, impl Sized>) -> &'static str {
    t.label()
}

/// The values of the «Форма» field of a type.
fn forms_of(legal: bool) -> Vec<(&'static str, &'static str)> {
    DeclForm::of(legal)
        .iter()
        .map(|f| (f.code(), f.label()))
        .collect()
}
