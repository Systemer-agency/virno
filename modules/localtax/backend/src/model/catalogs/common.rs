//! Shared by several of the module's catalogs: card tables ([`CardTable`]), the relief table
//! ([`ReliefRow`]), the КАТОТТГ code, the link to a fixed asset and the relief checks.

use std::marker::PhantomData;

use engine::acc::ChartAccount;
use engine::prelude::*;
use engine::typed::{DocFields, FieldId, FieldSet, TypedRow};
use kernel::{Katottg, Percent};

use crate::domain::codes::digits;
use crate::model::accounts::EXPENSE_ACCOUNTS;

/// A table of a card: the array `data.<name>` of rows of `R` (the catalogs keep their tables in
/// `data`, not in the tables of a document).
pub struct CardTable<R> {
    name: &'static str,
    label: &'static str,
    _r: PhantomData<fn() -> R>,
}

impl<R> Clone for CardTable<R> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<R> Copy for CardTable<R> {}

impl<R: FieldSet> CardTable<R> {
    pub const fn new(name: &'static str, label: &'static str) -> Self {
        CardTable {
            name,
            label,
            _r: PhantomData,
        }
    }

    /// The key of the table in `data`.
    pub const fn name(self) -> &'static str {
        self.name
    }

    /// The metadata of the table: the fields of `R`.
    pub fn meta(self) -> TableMeta {
        TableMeta::new(self.name, self.label, R::field_metas())
    }

    /// The rows of the table (a value that is not an object is skipped).
    pub fn rows(self, data: &Row) -> Vec<Row> {
        data.get(self.name)
            .and_then(Value::as_array)
            .map(|rows| rows.iter().filter_map(|r| r.as_object().cloned()).collect())
            // saturate: a blank value on a card stays blank
            .unwrap_or_default()
    }

    /// The rows as drafts, read as the getters of `Fields` read them: a blank field is `None` and a
    /// malformed value is an error.
    pub fn drafts(self, data: &Row) -> Result<Vec<R::Draft>> {
        self.rows(data)
            .iter()
            .map(|r| R::read_draft(r).strict())
            .collect()
    }

    /// The path of a field of a row in the errors of a save: `data.reliefs[0].percent`.
    pub fn path<T: ?Sized>(self, i: usize, field: FieldId<T, impl Sized>) -> String {
        format!("data.{}[{i}].{}", self.name, field.name())
    }
}

/// The value of `field` in `row` as typed, which the message about a malformed value quotes; empty
/// if blank.
pub(crate) fn typed_text<T: ?Sized>(row: &Row, field: FieldId<T, impl Sized>) -> String {
    // The quote of a message about a malformed value: a value of another shape as its JSON.
    match row.stored_at(field) {
        None | Some(serde_json::Value::Null) => String::new(),
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

/// A relief (the table `reliefs` of a land plot and of real estate).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ReliefRow {
    #[field(label = "Право з")]
    pub from: Date,
    #[field(label = "Право по")]
    pub to: Option<Date>,
    #[field(
        label = "Код пільги",
        hint = "Код за Довідником пільг ДПС, 8 цифр",
        semantic(FieldSemantic::Code)
    )]
    pub code: Option<String>,
    // A relief frees a share of the tax: 0–100 %.
    #[field(label = "Розмір пільги, %", ctor = decimal, range(0, 100))]
    pub percent: Percent,
    #[field(label = "Підстава (рішення ради, норма)")]
    pub basis: Option<String>,
}

/// The table of reliefs.
pub const RELIEFS: CardTable<ReliefRow> = CardTable::new("reliefs", "Пільги");

/// Кодифікатор адміністративно-територіальних одиниць (наказ Мінрегіону № 290 від 26.11.2020
/// (unverified)): «UA» and 17 digits (`kernel::Katottg`).
pub(super) const KATOTTG_PATTERN: &str = r"^UA\d{17}$";

/// The choice of an object's expense account (П(С)БО 16): a leaf account, 23, 91, 92, 93 or 94; any
/// other account is a warning. «Адреса витрат» of an object's tax consists of the account (a leaf;
/// limiting it to the expense accounts is a soft rule), the item of expenses (`item_hint`: the item
/// of the tax when blank) and the division.
pub(crate) fn expense_address(f: FieldMeta, item_hint: &str) -> FieldMeta {
    f.address_account(|a| {
        a.hint("Порожньо — 92 «Адміністративні витрати»")
            .choice(ChoiceParam::value(
                engine::meta::LEAF_PARAM,
                Value::Bool(true),
            ))
            .choice(ChoiceParam::values("$account", EXPENSE_ACCOUNTS).soft())
    })
    .address_part::<engine::kinds::ExpenseItem>("Стаття витрат", |p| p.hint(item_hint))
    .address_part::<engine::kinds::Division>("Підрозділ", |p| p)
}

/// The hint of the field «Основний засіб» for an object kept on `account`.
pub(super) fn asset_hint<K>(f: FieldMeta, account: ChartAccount<K>) -> FieldMeta {
    f.hint(&format!(
        "Картка ОЗ на рахунку {}, якщо об'єкт обліковується як основний засіб",
        account.code()
    ))
}

/// Reports an object's КАТОТТГ code that is not «UA» and 17 digits; a blank code is not checked.
pub(super) fn katottg_error<T: ?Sized>(
    data: &Row,
    field: FieldId<T, impl Sized>,
    errors: &mut Vec<FieldError>,
) {
    let text = typed_text(data, field);
    if !text.trim().is_empty() && Katottg::parse(text.trim()).is_err() {
        errors.push(FieldError::new(
            format!("data.{}", field.name()),
            "Код АТО за КАТОТТГ — «UA» і 17 цифр",
        ));
    }
}

pub(super) fn relief_errors(d: &Row, errors: &mut Vec<FieldError>) -> Result<()> {
    let f = ReliefRow::F;
    for (i, row) in RELIEFS.drafts(d)?.iter().enumerate() {
        let n = i + 1;
        if let Some(p) = row.percent
            && (p.value() <= Decimal::ZERO || p > Percent::HUNDRED)
        {
            errors.push(FieldError::new(
                RELIEFS.path(i, f.percent),
                format!("Пільги, рядок {n}: розмір пільги — від 0 до 100 %"),
            ));
        }
        if let (Some(from), Some(to)) = (row.from, row.to)
            && to < from
        {
            errors.push(FieldError::new(
                RELIEFS.path(i, f.to),
                format!("Пільги, рядок {n}: кінець права раніший за початок"),
            ));
        }
        // saturate: a row without a code matches none
        let code = row.code.as_deref().unwrap_or_default().trim();
        if !code.is_empty() && !(code.len() == 8 && digits(code)) {
            errors.push(FieldError::new(
                RELIEFS.path(i, f.code),
                format!("Пільги, рядок {n}: код пільги — 8 цифр за Довідником пільг ДПС"),
            ));
        }
    }
    Ok(())
}
