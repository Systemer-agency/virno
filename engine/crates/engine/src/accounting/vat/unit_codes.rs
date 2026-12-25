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
//!
//! The law asks the IMEI «кожної одиниці» and does not say whether a phone with two radio modules
//! needs both. How many are needed is a separate dated norm ([`VAT_IMEI_PER_UNIT_RULE`],
//! [`ImeiRule`]): at least one, and a count other than «IMEI на одиницю» of the item card is a
//! warning ([`imei_findings`]). The texts on the count of the units are here too, so that the sale,
//! the tax invoice and the Z-report say the same.

use kernel::values::unit_codes::{UnitCode, UnitCodeKind, UnitCodes};
use kernel::{Date, Qty};

use crate::accounting::catalogs::ItemData;
use crate::accounting::norms::keys::{
    NormRow, NormVariants, VAT_IMEI_PER_UNIT_RULE, VAT_UNIT_CODE_GOODS,
};
use crate::catalog::CatalogItem;
use crate::error::{Error, Result};
use crate::notice::EngineVatNotice;
use crate::platform::ledger::norms::{NormColumn, NormUnit, NormVariant};
use crate::posting::PostingReads;
use crate::typed::TypedRow;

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

/// How many IMEI of one phone a tax invoice needs: the variants of the norm
/// `vat_imei_per_unit_rule`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImeiRule {
    /// At least one; a count other than that of the item card is a warning.
    AtLeastOne,
    /// As many as the item card says: fewer is an error.
    AllExpected,
}

impl NormVariants for ImeiRule {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "AT_LEAST_ONE",
            label: "щонайменше один IMEI на телефон; інша кількість, ніж у картці товару, — попередження",
        },
        NormVariant {
            code: "ALL_EXPECTED",
            label: "усі IMEI телефона за карткою товару: менше — документ не проводиться",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "AT_LEAST_ONE" => Some(ImeiRule::AtLeastOne),
            "ALL_EXPECTED" => Some(ImeiRule::AllExpected),
            _ => None,
        }
    }
}

/// The rule in force on `date`; `None` before its first version (no IMEI is required then).
pub fn imei_rule<C: crate::posting::BoundedReads + ?Sized>(
    ctx: &C,
    date: Date,
) -> Result<Option<ImeiRule>> {
    VAT_IMEI_PER_UNIT_RULE.on(ctx, date)
}

/// How many IMEI a phone of the item `card` has: «IMEI на одиницю» of the card, blank means one.
pub fn imei_expected(card: &CatalogItem) -> Result<usize> {
    let n = match card.data.read(ItemData::F.imei_per_unit)? {
        Some(n) => usize::try_from(n).map_err(|_| {
            Error::internal(format!(
                "«IMEI на одиницю» картки «{}» — {n}",
                card.name.trim()
            ))
        })?,
        None => 1,
    };
    // The card takes no number below one.
    Ok(n.max(1))
}

/// What [`imei_findings`] says about the count of the IMEI of the units of a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImeiFinding {
    /// The document is not posted.
    Error(String),
    /// The document is posted with this notice.
    Warning(EngineVatNotice, String),
}

/// Compares the count of the IMEI of every unit of a row with the item card, under the rule
/// `rule`: units with fewer IMEI and units with more. One finding for all the units with the same
/// count, named by their numbers in the row. `codes` are the codes of a row whose goods need an
/// IMEI ([`Requirement::Required`]).
pub fn imei_findings(
    rule: Option<ImeiRule>,
    card: &CatalogItem,
    codes: &UnitCodes,
) -> Result<Vec<ImeiFinding>> {
    let Some(rule) = rule else {
        return Ok(Vec::new());
    };
    let expected = imei_expected(card)?;
    let mut by_count: std::collections::BTreeMap<usize, Vec<usize>> =
        std::collections::BTreeMap::new();
    for (i, u) in codes.iter().enumerate() {
        let n = u.codes().len();
        if n != expected {
            by_count.entry(n).or_default().push(i + 1);
        }
    }
    Ok(by_count
        .into_iter()
        .map(|(n, units)| {
            let (phones, each) = if units.len() == 1 {
                ("телефона", "")
            } else {
                ("телефонів", "по ")
            };
            let head = format!("Для {phones} {} зазначено {each}{n} IMEI", numbers(&units));
            if n > expected {
                return ImeiFinding::Warning(
                    EngineVatNotice::ImeiMoreThanExpected,
                    format!(
                        "{head}, у картці товару — {expected}. Перевірте коди або кількість у картці."
                    ),
                );
            }
            let fewer = format!("{head} з {expected} (товар «{}»)", card.name.trim());
            match rule {
                ImeiRule::AtLeastOne => ImeiFinding::Warning(
                    EngineVatNotice::ImeiFewerThanExpected,
                    format!(
                        "{fewer}. Закон вимагає IMEI кожної одиниці (пп. «е» п. 201.1 ПКУ) і не каже, чи всі IMEI телефона з кількома модулями зв'язку; роз'яснення ДПС про це немає. Якщо телефон має другий IMEI — додайте його."
                    ),
                ),
                ImeiRule::AllExpected => ImeiFinding::Error(format!(
                    "{fewer}. У податковій накладній зазначаються всі IMEI кожної одиниці (пп. «е» п. 201.1 ПКУ) — додайте їх через «/» або виправте кількість у картці товару"
                )),
            }
        })
        .collect())
}

/// Numbers in ascending order as text, runs of three and more shortened: «1, 2», «1–4, 7».
fn numbers(units: &[usize]) -> String {
    let mut out: Vec<String> = Vec::new();
    for run in units.chunk_by(|a, b| a + 1 == *b) {
        match run {
            [first, _, .., last] => out.push(format!("{first}–{last}")),
            _ => out.extend(run.iter().map(ToString::to_string)),
        }
    }
    out.join(", ")
}

/// The wording of a kind of code for a sentence: «VIN-код кожного транспортного засобу», «IMEI
/// кожної одиниці».
pub fn each_unit(kind: UnitCodeKind) -> &'static str {
    match kind {
        UnitCodeKind::Vin => "VIN-код кожного транспортного засобу",
        UnitCodeKind::Imei => "IMEI кожної одиниці",
    }
}

/// The other kind of code (a VIN of a phone is the wrong one, and the other way round).
pub fn other_kind(kind: UnitCodeKind) -> UnitCodeKind {
    match kind {
        UnitCodeKind::Vin => UnitCodeKind::Imei,
        UnitCodeKind::Imei => UnitCodeKind::Vin,
    }
}

/// The error of a row that names a number of units other than its whole quantity `qty`. `intro` is
/// the beginning of the sentence before [`each_unit`]. More phones than the quantity, none of them
/// joined with «/», are most likely the several IMEI of the same phones: the program never pairs
/// them itself, and the text says how to write them.
pub fn count_error(kind: UnitCodeKind, qty: Qty, codes: &UnitCodes, intro: &str) -> String {
    let named = codes.len();
    let more = codes.units() > qty;
    let qty = qty.decimal().normalize();
    let joined = codes.iter().any(|u| u.codes().len() > 1);
    match kind {
        UnitCodeKind::Imei if !joined && more => {
            let units = match u64::try_from(qty) {
                Ok(n) => kernel::words::counted(n, ["одиницю", "одиниці", "одиниць"]),
                // saturate: a fractional quantity takes the genitive singular
                Err(_) => format!("{qty} одиниці"),
            };
            format!(
                "Зазначено {} на {units}. Якщо телефон має кілька IMEI, з'єднайте їх знаком «/»: 350000000000014/350000000000022",
                kernel::words::counted(named, ["код", "коди", "кодів"])
            )
        }
        UnitCodeKind::Imei => format!(
            "{intro} {} (пп. «е» п. 201.1 ПКУ) — кількість {qty}, одиниць з IMEI: {named}",
            each_unit(kind)
        ),
        UnitCodeKind::Vin => format!(
            "{intro} {} (пп. «е» п. 201.1 ПКУ) — кількість {qty}, зазначено кодів: {named}",
            each_unit(kind)
        ),
    }
}

/// The error of a vehicle with several codes joined with «/»: it has one VIN code.
pub fn joined_vin(kind: UnitCodeKind, codes: &UnitCodes) -> Option<String> {
    if kind != UnitCodeKind::Vin {
        return None;
    }
    let unit = codes.iter().find(|u| u.codes().len() > 1)?;
    Some(format!(
        "«{unit}»: транспортний засіб має один VIN-код; знак «/» з'єднує лише IMEI одного телефона"
    ))
}

/// The IMEI that stand in two rows of one document: `(row, the text)` for every row that repeats
/// one of an earlier row. `rows` gives the index of each row and its codes; a code repeated within
/// one row is an error of the field itself.
pub fn repeated_imei<'a>(
    rows: impl IntoIterator<Item = (usize, &'a UnitCodes)>,
) -> Vec<(usize, String)> {
    let mut seen: std::collections::BTreeMap<&UnitCode, usize> = std::collections::BTreeMap::new();
    let mut out = Vec::new();
    for (i, codes) in rows {
        let mut first: Option<(&UnitCode, usize)> = None;
        for c in codes.codes() {
            match seen.get(c) {
                Some(row) if *row != i => {
                    first.get_or_insert((c, *row));
                }
                Some(_) => {}
                None => {
                    seen.insert(c, i);
                }
            }
        }
        if let Some((c, row)) = first {
            out.push((i, format!("IMEI «{c}» уже зазначено в рядку {}", row + 1)));
        }
    }
    out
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

    fn codes(text: &str) -> UnitCodes {
        UnitCodes::parse(text).unwrap()
    }

    #[test]
    fn the_units_of_one_count_are_named_together() {
        assert_eq!(numbers(&[3]), "3");
        assert_eq!(numbers(&[1, 2]), "1, 2");
        assert_eq!(numbers(&[1, 2, 3, 4, 7, 9, 10]), "1–4, 7, 9, 10");
    }

    #[test]
    fn more_codes_than_phones_without_a_slash_ask_to_join_them() {
        let six = codes(
            "350000000000014, 350000000000022, 350000000000030, 350000000000048, 350000000000055, 350000000000063",
        );
        assert_eq!(
            count_error(UnitCodeKind::Imei, Qty::from_int(3), &six, "Зазначається"),
            "Зазначено 6 кодів на 3 одиниці. Якщо телефон має кілька IMEI, з'єднайте їх знаком «/»: 350000000000014/350000000000022"
        );
        let two = codes("350000000000014/350000000000022, 350000000000030");
        assert_eq!(
            count_error(UnitCodeKind::Imei, Qty::from_int(3), &two, "Зазначається"),
            "Зазначається IMEI кожної одиниці (пп. «е» п. 201.1 ПКУ) — кількість 3, одиниць з IMEI: 2"
        );
        let cars = codes("WVWZZZ1KZ6W612305, 12345678901234567");
        assert_eq!(
            count_error(UnitCodeKind::Vin, Qty::from_int(1), &cars, "Зазначається"),
            "Зазначається VIN-код кожного транспортного засобу (пп. «е» п. 201.1 ПКУ) — кількість 1, зазначено кодів: 2"
        );
    }

    #[test]
    fn an_imei_of_an_earlier_row_is_a_repeat_once_a_row() {
        let (a, b, c) = (
            codes("350000000000014/350000000000022"),
            codes("350000000000030/350000000000014, 350000000000022"),
            codes("350000000000048"),
        );
        assert_eq!(
            repeated_imei([(0, &a), (1, &b), (2, &c)]),
            [(
                1,
                "IMEI «350000000000014» уже зазначено в рядку 1".to_string()
            )]
        );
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
