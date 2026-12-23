//! Goods for which a tax invoice identifies every unit: by the VIN code for a vehicle of the
//! товарні позиції 8702–8705 and by the IMEI for a phone of 8517 13 00 00 or 8517 14 00 00 УКТ ЗЕД
//! (пп. «е» п. 201.1 ПКУ as amended by Закон № 5064-IX від 11.11.2026, in force from 01.01.2027
//! under розд. II п. 1 of the law).
//!
//! The list is the core norm-list `vat_unit_code_goods` ([`VAT_UNIT_CODE_GOODS`]): a row is a УКТ
//! ЗЕД code (a товарна позиція of 4 digits or a full code of 10) and the kind of the unit code
//! (`VIN`, `IMEI`). Nothing is required before its first version; a new wording of the subparagraph
//! is a new version, not a code change (law-literals). The sale (`mod-trade`) and the tax invoice
//! and its adjustment (`mod-vat`) ask the same reader, [`requirement`], with the code of their row
//! on the date of their document.

use kernel::Date;
use kernel::values::unit_codes::UnitCodeKind;

use crate::accounting::norms::keys::{NormRow, VAT_UNIT_CODE_GOODS};
use crate::error::Result;
use crate::platform::ledger::norms::{NormColumn, NormUnit};
use crate::posting::PostingReads;

/// The kind of unit code in a row of the list (`VIN`, `IMEI`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum UnitCodeColumn {
    Vin,
    Imei,
}

impl From<UnitCodeColumn> for UnitCodeKind {
    fn from(c: UnitCodeColumn) -> Self {
        match c {
            UnitCodeColumn::Vin => UnitCodeKind::Vin,
            UnitCodeColumn::Imei => UnitCodeKind::Imei,
        }
    }
}

/// A row of the norm-list `vat_unit_code_goods`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnitCodeGoodsRow {
    /// The code of УКТ ЗЕД without spaces: a товарна позиція (`8703`) or a full code
    /// (`8517130000`). A code of a row of goods that begins with it is in the list.
    pub code: String,
    /// What identifies a unit of these goods.
    pub kind: UnitCodeColumn,
    /// The words of the law («транспортні засоби товарної позиції 8703»).
    pub goods: String,
}

impl NormRow for UnitCodeGoodsRow {
    const COLUMNS: &'static [NormColumn] = &[
        NormColumn {
            name: "code",
            label: "Код товару згідно з УКТ ЗЕД (товарна позиція або повний код)",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "kind",
            label: "Код одиниці товару в податковій накладній (VIN — VIN-код, IMEI — IMEI)",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "goods",
            label: "Товари за текстом закону",
            unit: NormUnit::Code,
        },
    ];
}

/// What the list in force on a date says about the УКТ ЗЕД code of a goods row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Requirement {
    /// The goods are in the list: every unit is identified by a code of this kind.
    Required(UnitCodeKind),
    /// The row's code is shorter than a code in the list and is its beginning (`8517` for a phone
    /// whose code in the list is `8517130000`). The code does not tell which goods these are, so
    /// the accountant is warned to state the full code ([`Requirement::notice`]).
    Ambiguous(UnitCodeGoodsRow),
    /// Nothing is required.
    None,
}

impl Requirement {
    /// The kind of code that every unit needs (`None` if it is not required or not known).
    pub fn required(&self) -> Option<UnitCodeKind> {
        match self {
            Requirement::Required(k) => Some(*k),
            Requirement::Ambiguous(_) | Requirement::None => None,
        }
    }

    /// The warning for a row whose code `code` does not tell which goods they are
    /// ([`Requirement::Ambiguous`], `engine.unit_code_goods_ambiguous`); `None` for the others.
    /// `at` is the place of the row in the document: its path and the row label with the text.
    pub fn notice(
        &self,
        code: &str,
        at: impl FnOnce(String) -> crate::error::FieldError,
    ) -> Option<crate::notice::Notice> {
        match self {
            Requirement::Ambiguous(r) => Some(format!(
                "код УКТ ЗЕД {} не показує, чи це товар коду {} ({}), для якого податкова накладна містить {} кожної одиниці (пп. «е» п. 201.1 ПКУ): зазначте повний код товару",
                code.trim(),
                r.code,
                r.goods,
                UnitCodeKind::from(r.kind).label()
            ))
            .map(|text| {
                crate::notice::Notice::on(
                    crate::notice::EngineVatNotice::UnitCodeGoodsAmbiguous,
                    at(text),
                )
            }),
            Requirement::Required(_) | Requirement::None => None,
        }
    }
}

/// The digits of a УКТ ЗЕД code as typed (`8517 13 00 00` → `8517130000`).
fn digits(code: &str) -> String {
    code.chars().filter(char::is_ascii_digit).collect()
}

/// The rows of the list in force on `date` (none before its first version).
pub fn goods_on<C: PostingReads + ?Sized>(ctx: &C, date: Date) -> Result<Vec<UnitCodeGoodsRow>> {
    Ok(match VAT_UNIT_CODE_GOODS.version(ctx, date)? {
        Some((rows, _)) => rows,
        None => Vec::new(),
    })
}

/// What the list in force on `date` requires of a goods row with the УКТ ЗЕД code `code` (the code
/// of the row or of its item's card). A blank code requires nothing (checking the code itself is a
/// separate check).
pub fn requirement<C: PostingReads + ?Sized>(
    ctx: &C,
    date: Date,
    code: &str,
) -> Result<Requirement> {
    Ok(requirement_in(&goods_on(ctx, date)?, code))
}

/// [`requirement`] in the rows `list`.
pub fn requirement_in(list: &[UnitCodeGoodsRow], code: &str) -> Requirement {
    let code = digits(code);
    if code.is_empty() {
        return Requirement::None;
    }
    if let Some(r) = list.iter().find(|r| code.starts_with(&digits(&r.code))) {
        return Requirement::Required(r.kind.into());
    }
    match list.iter().find(|r| digits(&r.code).starts_with(&code)) {
        Some(r) => Requirement::Ambiguous(r.clone()),
        None => Requirement::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Vec<UnitCodeGoodsRow> {
        serde_json::from_str(
            r#"[{"code": "8703", "kind": "VIN", "goods": "т. п. 8703"},
                {"code": "8517130000", "kind": "IMEI", "goods": "смартфони"}]"#,
        )
        .unwrap()
    }

    #[test]
    fn a_code_that_begins_with_a_code_of_the_list_requires_its_kind() {
        let l = list();
        assert_eq!(
            requirement_in(&l, "8703 23 19 90"),
            Requirement::Required(UnitCodeKind::Vin)
        );
        assert_eq!(
            requirement_in(&l, "8703"),
            Requirement::Required(UnitCodeKind::Vin)
        );
        assert_eq!(
            requirement_in(&l, "8517130000"),
            Requirement::Required(UnitCodeKind::Imei)
        );
        assert_eq!(requirement_in(&l, "8517620000"), Requirement::None);
        assert_eq!(requirement_in(&l, ""), Requirement::None);
    }

    #[test]
    fn a_shorter_code_of_a_listed_one_is_ambiguous() {
        let r = requirement_in(&list(), "8517");
        assert_eq!(r, Requirement::Ambiguous(list()[1].clone()));
        assert_eq!(r.required(), None);
        let n = r
            .notice("8517", |t| {
                crate::error::FieldError::new("goods[0].item", t)
            })
            .unwrap();
        assert_eq!(n.code(), "engine.unit_code_goods_ambiguous");
        assert_eq!(n.field(), Some("goods[0].item"));
        let w = n.message();
        assert!(
            w.contains("8517130000 (смартфони)") && w.contains("IMEI"),
            "{w}"
        );
        assert!(matches!(
            requirement_in(&list(), "870"),
            Requirement::Ambiguous(_)
        ));
    }
}
