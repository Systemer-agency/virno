//! The core's declarative catalogs: metadata without its own behavior (warehouse, currency, unit,
//! expense and income items, terms of provisions, taxes). Each card is a structure
//! (`#[derive(CatalogFields)]`), each catalog has its marker type (`Ref<Warehouse>`, `Code<…>`),
//! and the predefined items are typed constants ([`super::seed`]).

use kernel::Address;
use serde_json::json;

use super::checks::data_error;
use crate::app::CoreBuilder;
use crate::catalog::CatalogItem;
use crate::ctx::ReadCtx;
use crate::error::{FieldError, Result};
use crate::kinds::{Employee, ExpenseItem, Tax};
use crate::meta::{CatalogTypeMeta, ChoiceParam, FieldSemantic};
use crate::posting::PostingReads;
use crate::typed::{
    Account, CardDraft, CatalogFields, CatalogInvariants, FieldEnum, FieldSet, Ref,
};

/// Terms of provisions on account 47 (НП(С)БО 1, рядки 1520 і 1660 балансу).
pub const TERMS: &[(&str, &str)] = &[
    ("current", "Поточні (до 12 місяців після дати балансу)"),
    (
        "long",
        "Довгострокові (понад 12 місяців після дати балансу)",
    ),
];

/// Items of current receivables by which the reserve for doubtful debts (38) is kept: its second
/// subconto «Статті дебіторської заборгованості». Інструкція № 291 sets no analytics for 38; the
/// enterprise does (загальні положення). The reserve reduces the balance sheet item in which the
/// receivable itself is shown (НП(С)БО 10 п. 7: a current receivable that is a financial asset is
/// shown at its net realizable value; НП(С)БО 25 розд. II п. 2.9, 2.11; Методичні рекомендації
/// № 433 п. 2.26, 2.27, 2.30, 2.32, 2.33): ф. 1 lines 1120, 1125, 1140, 1155 by the rules of the
/// editions (`mod-statements`, `sub.kind = receivable_item`). A blank item is shown as `trade`
/// (line 1125, the rule of 38 without a filter). `other` covers 372 and 374–377. 378 (state target
/// funds) and 379 (derivatives) are not part of the calculation base of the reserve (НП(С)БО 13
/// п. 4, НП(С)БО 25 розд. II п. 2.10; Інструкція № 291: 379 is closed every month), so they have no
/// reserve item.
pub const RECEIVABLE_ITEMS: &[(&str, &str)] = &[
    ("trade", "За продукцію, товари, роботи, послуги"),
    ("bills", "Векселі одержані"),
    ("accrued_income", "Нараховані доходи"),
    ("other", "Інша поточна дебіторська заборгованість"),
];

/// The codes of the declarative catalogs.
pub const WAREHOUSE: &str = "warehouse";
pub const CURRENCY: &str = "currency";
pub const UNIT: &str = "unit";
pub const INCOME_ITEM: &str = "income_item";
pub const TERM: &str = "term";
pub const RECEIVABLE_ITEM: &str = "receivable_item";

crate::catalog_kind!(
    /// «Склад».
    pub Warehouse = WAREHOUSE
);
crate::catalog_kind!(
    /// «Валюта» (ISO 4217): the catalog; the code of a currency is `kernel::Currency`.
    pub Currency = CURRENCY
);
crate::catalog_kind!(
    /// «Одиниця виміру».
    pub Unit = UNIT
);
crate::catalog_kind!(
    /// «Стаття доходів».
    pub IncomeItem = INCOME_ITEM
);
crate::catalog_kind!(
    /// «Строк забезпечення».
    pub Term = TERM
);
crate::catalog_kind!(
    /// «Стаття дебіторської заборгованості» ([`RECEIVABLE_ITEMS`]).
    pub ReceivableItem = RECEIVABLE_ITEM
);

/// The kind of a warehouse (`warehouse.kind`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WarehouseKind {
    #[value(code = "WHOLESALE", label = "Оптовий")]
    Wholesale,
    #[value(code = "RETAIL", label = "Роздрібний")]
    Retail,
}

/// The card of a warehouse (`warehouse.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct WarehouseData {
    #[field(key, label = "Вид", default_value(json!("WHOLESALE")), summary)]
    pub kind: WarehouseKind,
    #[field(label = "Адреса")]
    pub address: Option<Address>,
    /// An employee record, not free text: the forms print the name from the individual's card and
    /// the position on the form's date ([`crate::people::signatory`]).
    #[field(
        label = "Матеріально відповідальна особа",
        meta = crate::accounting::people::mvo_of_card
    )]
    pub responsible: Option<Ref<Employee>>,
}
crate::typed_catalog!(Warehouse => WarehouseData);

/// The card of a currency (`currency.data`; the item code is the letter code of ISO 4217).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct CurrencyData {
    /// ISO 4217: a numeric currency code has 3 digits (980 — гривня).
    #[field(
        label = "Цифровий код",
        semantic(FieldSemantic::CurrencyCode),
        max_length(3),
        summary
    )]
    pub numeric_code: Option<String>,
    #[field(label = "Повна назва")]
    pub full_name: Option<String>,
    /// «грн», «дол. США»: the currency is found by it too.
    #[field(
        label = "Скорочена назва",
        hint = "Як пишуть у сумах: «грн», «дол. США»"
    )]
    pub short_name: Option<String>,
}
crate::typed_catalog!(Currency => CurrencyData);

/// Checks a currency card's codes against ISO 4217. НБУ rates, ДПС XML and print forms know a
/// currency only by its letter code, so a card with a code the standard does not know («XYZ»,
/// «usd») is a currency that exists nowhere.
///
/// * the letter code (the item code) is exactly a code of ISO 4217 List One: three upper-case Latin
///   letters ([`kernel::Currency::iso`]);
/// * the numeric code, when given, is that of the same currency (USD — 840); with a letter code
///   outside the list, it is a numeric code from the list.
///
/// ISO 4217 «Codes for the representation of currencies», List One of 17.09.2026 (SIX, the
/// maintenance agency; `kernel::values::currency::iso4217`); in Ukraine, «Класифікатор іноземних
/// валют та банківських металів», постанова Правління НБУ від 04.02.1998 № 34 (unverified).
///
/// `catalog.save` rejects a card with these problems (errors, [`CatalogInvariants`]). A card that
/// an old database saved before the check is read as it is and shows them as warnings
/// ([`currency_warnings`]).
pub fn currency_code_problems(code: &str, numeric: Option<&str>) -> Vec<FieldError> {
    let f = <CurrencyData as FieldSet>::F;
    let mut out = Vec::new();
    // A numeric code longer than 3 is reported by the field length error (`max_length(3)`), which
    // the card's own rules would otherwise replace (the scenario `engine-data/field-constraints`).
    let numeric = numeric
        .map(str::trim)
        .filter(|n| !n.is_empty() && n.chars().count() <= 3);
    match kernel::Currency::iso(code).and_then(|c| Some((c, c.iso_numeric()?))) {
        Some((currency, expected)) => {
            if let Some(n) = numeric
                && kernel::IsoNumeric::parse(n) != Some(expected)
            {
                out.push(not_iso(data_error(
                    f.numeric_code,
                    format!(
                        "Цифровий код «{n}» не відповідає валюті {currency} за ISO 4217: має бути \
                         {expected}"
                    ),
                )));
            }
        }
        None => {
            let hint = if let Some(upper) = kernel::Currency::iso(&code.to_ascii_uppercase()) {
                format!(": літерний код пишуть великими літерами — {upper}")
            } else if let Some(letters) =
                kernel::IsoNumeric::parse(code).and_then(kernel::Currency::iso_by_numeric)
            {
                format!(": це цифровий код, літерний — {letters}")
            } else {
                String::new()
            };
            out.push(not_iso(FieldError::new(
                "code",
                format!("Код валюти «{code}» не входить до ISO 4217{hint}"),
            )));
            if let Some(n) = numeric
                && kernel::IsoNumeric::parse(n)
                    .and_then(kernel::Currency::iso_by_numeric)
                    .is_none()
            {
                out.push(not_iso(data_error(
                    f.numeric_code,
                    format!("Цифровий код «{n}» не входить до ISO 4217"),
                )));
            }
        }
    }
    out
}

/// A problem with a currency card's codes as the notice `engine.currency_code_not_iso4217` (its
/// code and action in the field message).
fn not_iso(at: FieldError) -> FieldError {
    crate::notice::Notice::on(crate::notice::EngineRecordNotice::CurrencyCodeNotIso, at).into()
}

/// The codes of a currency card by ISO 4217 ([`currency_code_problems`]): a new or edited card
/// is not saved with them.
impl CatalogInvariants for Currency {
    type Reading = CardDraft<Currency>;

    fn check(
        card: &Self::Reading,
        _ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        errors.extend(currency_code_problems(
            &card.item.code,
            card.data.numeric_code.as_deref(),
        ));
        Ok(())
    }
}

/// Warnings for a currency card read from the database: a card saved before the ISO 4217 check
/// keeps its code and is read as it is, and the card and the list show what is wrong with it.
fn currency_warnings(_ctx: &ReadCtx<'_>, item: &CatalogItem) -> Result<Vec<FieldError>> {
    // saturate(input): `currency_warnings` reads the input of a form, card or draft before it is
    // saved; the generic save check names a malformed field
    let data = CurrencyData::read_draft(&item.data).value;
    Ok(currency_code_problems(
        &item.code,
        data.numeric_code.as_deref(),
    ))
}

/// The card of a unit of measure (`unit.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct UnitData {
    /// Графа 5 розділу Б податкової накладної (`RXXXXG105_2S`, XSD `DGI4lz`): 4 digits of ДК
    /// 011-96. Free text («шт») is rejected when the card is saved.
    #[field(
        label = "Код КСПОВО",
        hint = "4 цифри за ДК 011-96, наприклад 2009 — штука, 0301 — кілограм. Одиниці «послуга» в класифікаторі немає: лишіть порожнім",
        semantic(FieldSemantic::Code),
        xml_tag = "RXXXXG105_2S",
        summary
    )]
    pub kspovo: Option<kernel::Kspovo>,
    #[field(label = "Повна назва")]
    pub full_name: Option<String>,
    /// The unit in the forms printed in English.
    #[field(
        label = "Назва англійською",
        hint = "Для документів англійською, наприклад «hour», «pcs»"
    )]
    pub name_en: Option<String>,
}
crate::typed_catalog!(Unit => UnitData);

/// The kind of an expense (`expense_item.kind`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExpenseKind {
    #[value(code = "DIRECT", label = "Прямі")]
    Direct,
    #[value(code = "OVERHEAD", label = "Загальновиробничі")]
    Overhead,
    #[value(code = "ADMIN", label = "Адміністративні")]
    Admin,
    #[value(code = "SELLING", label = "На збут")]
    Selling,
    #[value(code = "OTHER", label = "Інші")]
    Other,
}

/// The card of an expense item (`expense_item.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct ExpenseItemData {
    /// Витрати — клас 9 або рахунок 23 (Інструкція № 291).
    #[field(key,
        label = "Рахунок витрат",
        choice(ChoiceParam::value("$leaf", json!(true))),
        choice(ChoiceParam::values("$account", &["9", "23"]).soft()),
        summary
    )]
    pub account: Option<Account>,
    #[field(label = "Вид", default_value(json!("OTHER")))]
    pub kind: Option<ExpenseKind>,
    /// The expense element for class 8 and section III of form № 2 (НП(С)БО 16; Інструкція № 291
    /// клас 8): the sub-account within the element the resource gives (812, 814), or a material
    /// element of a service (803 — energy). If empty, the element follows the resource (the credit
    /// account), and anything else goes to 84 (`engine::costs::element`).
    #[field(
        label = "Елемент витрат (клас 8)",
        hint = "Субрахунок 80–84; порожньо — за рахунком ресурсу (20, 66, 65, 13), інакше 84",
        choice(ChoiceParam::value("$leaf", json!(true))),
        choice(ChoiceParam::values("$account", &["80", "81", "82", "83", "84"]).soft())
    )]
    pub cost_element: Option<Account>,
}
crate::typed_catalog!(ExpenseItem => ExpenseItemData);

/// The card of an income item (`income_item.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct IncomeItemData {
    /// Доходи — клас 7 (Інструкція № 291).
    #[field(key,
        label = "Рахунок доходів",
        choice(ChoiceParam::value("$leaf", json!(true))),
        choice(ChoiceParam::values("$account", &["7"]).soft()),
        summary
    )]
    pub account: Option<Account>,
}
crate::typed_catalog!(IncomeItem => IncomeItemData);

/// The card of a tax (`tax.data`). Payee details of a tax payment: the bank does not accept a
/// payment instruction without them (Інструкція НБУ № 163 про безготівкові розрахунки).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct TaxData {
    #[field(
        label = "Рахунок розрахунків",
        choice(ChoiceParam::value("$leaf", json!(true))),
        summary
    )]
    pub account: Account,
    #[field(label = "Код бюджетної класифікації", semantic(FieldSemantic::Code))]
    pub budget_code: Option<String>,
    #[field(
        label = "Найменування отримувача",
        hint = "Наприклад, «ГУК у м.Києві/Печерс.р-н/11010100»"
    )]
    pub payee_name: Option<String>,
    /// The payee is a treasury body, so this is an 8-digit ЄДРПОУ code (Положення про ЄДРПОУ,
    /// постанова КМУ № 118 (unverified)), parsed as `kernel::Edrpou` ([`TaxData::payee`]).
    #[field(
        label = "Код отримувача (ЄДРПОУ)",
        semantic(FieldSemantic::Edrpou),
        max_length(8)
    )]
    pub payee_code: Option<String>,
    #[field(label = "Рахунок отримувача (IBAN)")]
    pub payee_iban: Option<String>,
}
crate::typed_catalog!(Tax => TaxData);

impl TaxData {
    /// The payee of the tax payment: its ЄДРПОУ and account, each parsed by its type (`None` when a
    /// detail is missing or malformed).
    pub fn payee(&self) -> Option<(kernel::Edrpou, super::BankAccountRef)> {
        let code = kernel::Edrpou::parse(self.payee_code.as_deref()?.trim()).ok()?;
        let account = super::BankAccountRef::parse(self.payee_iban.as_deref()?, None).ok()?;
        Some((code, account))
    }
}

/// Registers the declarative catalogs (between the catalog types and the subconto kinds).
pub(super) fn register(app: &mut CoreBuilder<'_>) {
    let tax = <TaxData as FieldSet>::F;
    let currency = <CurrencyData as FieldSet>::F;
    let unit = <UnitData as FieldSet>::F;
    app.catalog(CatalogTypeMeta::of(WAREHOUSE, "Склад", "Склади").data_of::<WarehouseData>());
    app.catalog(
        CatalogTypeMeta::of(CURRENCY, "Валюта", "Валюти")
            // The letter code of ISO 4217 (UAH), next to «Цифровий код» (980).
            .code_label("Літерний код")
            .search_by(&[
                "code",
                "name",
                currency.numeric_code.name(),
                currency.full_name.name(),
                currency.short_name.name(),
            ])
            .presentation("{code} {name}")
            .data_of::<CurrencyData>(),
    )
    .typed::<Currency>()
    .invariants();
    app.app().catalog_warnings(CURRENCY, currency_warnings);
    app.catalog(
        CatalogTypeMeta::of(UNIT, "Одиниця виміру", "Одиниці виміру")
            // The seeded units are named by program codes (`pcs`, `kg`, `l`, `service`), by which
            // modules and test cases find them; the accountant reads the name («шт») and the КСПОВО
            // code.
            .internal_codes()
            .search_by(&["code", "name", unit.kspovo.name(), unit.full_name.name()])
            .data_of::<UnitData>(),
    );
    app.catalog(
        CatalogTypeMeta::of(
            <ExpenseItem as crate::typed::Kind>::CODE,
            "Стаття витрат",
            "Статті витрат",
        )
        .hierarchical()
        // The seeded items are named by codes of the program (`overhead_variable`, `fx_loss`), not
        // shown to the accountant.
        .internal_codes()
        .data_of::<ExpenseItemData>(),
    );
    app.catalog(
        CatalogTypeMeta::of(INCOME_ITEM, "Стаття доходів", "Статті доходів")
            .hierarchical()
            .internal_codes()
            .data_of::<IncomeItemData>(),
    );
    app.catalog(
        // `current`, `long`: codes of the program
        CatalogTypeMeta::of(TERM, "Строк забезпечення", "Строки забезпечень")
            .internal_codes()
            // Provisions belong to a legal entity (НП(С)БО 11).
            .applies(crate::platform::meta::sections::Visibility::legal_entity()),
    );
    app.catalog(
        // `trade`, `bills`, `accrued_income`, `other`: codes of the program, as the terms
        CatalogTypeMeta::of(
            RECEIVABLE_ITEM,
            "Стаття дебіторської заборгованості",
            "Статті дебіторської заборгованості",
        )
        .internal_codes()
        // The receivables of the balance sheet and the doubtful debts of a legal entity
        // (НП(С)БО 10)
        .applies(crate::platform::meta::sections::Visibility::legal_entity()),
    );
    app.catalog(
        // `advance`, `pending_adjustment`, `goods_at_agent`, `undefined`: the kinds of a 643
        // balance that the program writes. They cannot be created from a picker, because the VAT
        // control knows only these.
        CatalogTypeMeta::of(
            crate::accounting::vat::balance_kind::VAT_BALANCE_KIND,
            "Вид залишку ПДВ",
            "Види залишку ПДВ",
        )
        // Only a VAT payer has balances on 643.
        .applies(crate::platform::meta::sections::Visibility::flag(
            crate::platform::meta::sections::ProfileFlag::VatPayer,
        ))
        .internal_codes()
        .not_creatable(),
    );
    app.catalog(
        CatalogTypeMeta::of(
            <Tax as crate::typed::Kind>::CODE,
            "Податок",
            "Податки та збори",
        )
        // `pdfo`, `military_levy`, `esv`…: codes of the program, as for the units (c-01)
        .internal_codes()
        .search_by(&["code", "name", tax.budget_code.name()])
        .data_of::<TaxData>(),
    )
    .typed::<Tax>()
    .invariants();
}
