//! `item`: item kinds and the accounts of an item.

use crate::meta::Condition;
use serde::Serialize;
use serde_json::json;

use kernel::Price;

use super::checks::{data_error, digits, digits_n};
use super::declarative::Unit;
use super::kzep::KzepCatalog;
use crate::accounting::vat::rates::ReducedService;
use crate::accounting::vat::{ITEM_VAT_RATES, VatRate};
use crate::catalog::{CatalogItem, CatalogType};
use crate::error::{FieldError, Result};
use crate::meta::{CatalogTypeMeta, ChoiceParam, FieldSemantic};
use crate::posting::PostingReads;
use crate::typed::{
    Account, CardDraft, CatalogFields, CatalogInvariants, Code, FieldEnum, FieldSet, Ref, TypedRow,
};

/// Kind of an item (`item.kind`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ItemKind {
    /// Товар (281).
    #[value(code = "GOODS", label = "Товар")]
    Goods,
    /// Сировина й матеріали (20x).
    #[value(code = "MATERIAL", label = "Сировина й матеріали")]
    Material,
    /// Малоцінні та швидкозношувані предмети (22).
    #[value(code = "LOW_VALUE", label = "Малоцінні та швидкозношувані предмети")]
    LowValue,
    /// Напівфабрикат власного виробництва (25).
    #[value(code = "SEMI", label = "Напівфабрикат")]
    Semi,
    /// Готова продукція (26).
    #[value(code = "PRODUCT", label = "Готова продукція")]
    Product,
    /// Послуга, робота.
    #[value(code = "SERVICE", label = "Послуга")]
    Service,
}

impl ItemKind {
    /// The kind of an item card. Blank means goods (the card's default). A damaged or unknown code
    /// is an error naming «Вид», not goods: a material or a service read as goods would take
    /// account 281 and the stock of goods.
    pub fn of(item: &CatalogItem) -> Result<Self> {
        Ok(item
            .data
            .read(FIELDS.kind)?
            // saturate: an item without a kind is goods (the default of the card)
            .unwrap_or(ItemKind::Goods))
    }

    /// Whether the item is kept in stock (quantitative accounting).
    pub fn is_stock(self) -> bool {
        self != ItemKind::Service
    }

    /// The kind of a stock item by the account its stock is kept on (Інструкція № 291: 20
    /// «Виробничі запаси», 22 «МШП», 25 «Напівфабрикати», 26 «Готова продукція», 27 «Продукція
    /// сільськогосподарського виробництва», 28 «Товари»): an item that the wizard's opening
    /// balances name on 201 is a material, on 26 a product. `None` if it is not a stock account.
    pub fn of_stock_account(account: &str) -> Option<Self> {
        [
            ItemKind::Material,
            ItemKind::LowValue,
            ItemKind::Semi,
            ItemKind::Product,
            ItemKind::Goods,
        ]
        .into_iter()
        .find(|k| k.stock_roots().iter().any(|r| account.starts_with(r)))
    }

    /// Synthetic accounts (Наказ 291) an explicit `stockAccount` of this kind may belong to.
    fn stock_roots(self) -> &'static [&'static str] {
        match self {
            ItemKind::Goods => &["28"],
            ItemKind::Material => &["20"],
            ItemKind::LowValue => &["22"],
            ItemKind::Semi => &["25"],
            ItemKind::Product => &["26", "27"],
            ItemKind::Service => &[],
        }
    }
}

/// Item kinds of the `item.kind` enum: the values of [`ItemKind`].
pub const ITEM_KINDS: &[(&str, &str)] = ItemKind::OPTIONS;

/// The code of the catalog of items.
pub const ITEM: &str = "item";

crate::catalog_kind!(
    /// «Номенклатура».
    pub Item = ITEM
);
crate::typed_catalog!(Item => ItemData);

/// The codes of УКТ ЗЕД of the phones whose card has «IMEI на одиницю»: the rows of the kind `IMEI`
/// of the norm list `vat_unit_code_goods` (a test compares them; the condition of a field's
/// visibility takes no norm).
const PHONE_CODES: &[&str] = &["8517130000", "8517140000"];

/// The card of an item (`item.data`). Every field declares its class. `posting_input` is what
/// document postings and calculators read; a change replays the calculators that read the card
/// (`platform::ledger::calc_reads`). `protected` is what only search, print, reports or draft
/// filling read; a change replays nothing. The closing reads no item field (it reads the entries
/// that postings wrote), so no field is `closing_input` and the fingerprint of a closed month does
/// not read the card. The data proves it: change every `protected` field of every card, and a full
/// repost writes the same rows.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
#[fields(classified)]
pub struct ItemData {
    // posting_input: the accounts of the stock, the revenue and the cost of a line (`item_accounts`)
    #[field(key, posting_input, label = "Вид", default_value(json!("GOODS")))]
    pub kind: ItemKind,
    // posting_input: the unit codes in tax invoice lines and retail reports (`unit_codes`)
    #[field(posting_input, label = "Одиниця виміру", summary)]
    pub unit: Option<Ref<Unit>>,
    /// Запаси обліковуються на кількісних субрахунках рахунків 20–28 (Інструкція до Плану
    /// рахунків, наказ Мінфіну № 291); точну відповідність виду перевіряє `ItemCatalog::validate`.
    // posting_input: the stock account of a line (`item_accounts`)
    #[field(
        posting_input,
        label = "Рахунок обліку запасу",
        hint = "Порожньо — за видом: товар 281, матеріали 201, МШП 22, напівфабрикат 25, продукція 26",
        choice(ChoiceParam::value("$leaf", json!(true))),
        choice(ChoiceParam::value("$quantitative", json!(true))),
        choice(
            ChoiceParam::map(
                "$account",
                Self::F.kind.name(),
                &[
                    (ItemKind::Goods.code(), &["28"]),
                    (ItemKind::Material.code(), &["20"]),
                    (ItemKind::LowValue.code(), &["22"]),
                    (ItemKind::Semi.code(), &["25"]),
                    (ItemKind::Product.code(), &["26", "27"]),
                ],
            )
            .soft()
        )
    )]
    pub stock_account: Option<Account>,
    /// The УКТЗЕД code of goods: 4–10 digits (п. 201.1 ПКУ — код товару згідно з УКТЗЕД; наказ МФУ
    /// № 1307 (unverified)). A service may keep its ДКПП here.
    // posting_input: the VAT of a supply and the sale of movable property read it
    // (`vat::supply`, `movable_sale`)
    #[field(
        posting_input,
        label = "Код УКТ ЗЕД",
        hint = "Для товарів: 4–10 цифр",
        semantic(FieldSemantic::Code),
        pattern(r"^(\d{4,10}|\d+([.-]\d+){0,5})$")
    )]
    pub uktzed: Option<String>,
    /// How many IMEI a phone of this item has: a phone with two radio modules has two. Blank means
    /// one ([`crate::accounting::vat::unit_codes::imei_expected`]). It checks the count of the IMEI
    /// in the documents and never limits it. Shown for the phones of the norm list
    /// `vat_unit_code_goods`.
    // protected: only the warnings on the count of the IMEI read it (`vat::unit_codes`)
    #[field(
        protected,
        label = "IMEI на одиницю",
        hint = "Скільки IMEI має один телефон: з двома SIM-картами — зазвичай 2. Порожньо — 1. За цим числом програма перевіряє IMEI в реалізації та податковій накладній",
        applies = crate::Visibility::flag(crate::ProfileFlag::VatPayer),
        visible_when(Condition::field_in(Self::F.uktzed, PHONE_CODES)),
        min(1)
    )]
    pub imei_per_unit: Option<i64>,
    // posting_input: the VAT of a supply of a service (`vat::supply`, reverse charge)
    #[field(
        posting_input,
        label = "Код ДКПП",
        hint = "Для послуг, наприклад 62.01 або 62.01.11",
        semantic(FieldSemantic::Code),
        pattern(r"^\d+([.-]\d+){0,5}$")
    )]
    pub dkpp: Option<String>,
    // posting_input: the lines of a tax invoice (`mod-vat` rows)
    #[field(
        posting_input,
        label = "Імпортований товар",
        default_value(json!(false)),
        hint = "Ознака імпортованого товару в податковій накладній (графа 3.2)"
    )]
    pub imported: bool,
    /// The item's VAT rate ([`VatRate`]; the options are [`ITEM_VAT_RATES`], without «Без ПДВ —
    /// продавець не є платником ПДВ»; the card keeps the code as text). Blank means the basic rate
    /// on the date, which only [`crate::accounting::vat::item_rate`] decides. Shown only to a VAT
    /// payer; the condition is a fact of the core's profile, not of the VAT module.
    // posting_input: the VAT of a line of a supply (`vat::supply`, `min_base`)
    #[field(
        posting_input,
        label = "Ставка ПДВ",
        ctor = enumeration(ITEM_VAT_RATES),
        default_value(json!("20")),
        applies = crate::Visibility::flag(crate::ProfileFlag::VatPayer)
    )]
    pub vat_rate: Option<VatRate>,
    // posting_input: the exempt supplies of the VAT (`vat::benefits`)
    #[field(
        posting_input,
        label = "Код пільги з ПДВ",
        hint = "8 цифр за Довідником податкових пільг; лише для ставки «Звільнено від ПДВ»",
        applies = crate::Visibility::flag(crate::ProfileFlag::VatPayer),
        semantic(FieldSemantic::Code),
        pattern(r"^\d{8}$")
    )]
    pub vat_benefit_code: Option<String>,
    /// For the form 9-ЗЕЗ: the service's КЗЕП code (наказ Держстату від 27.02.2013 № 69 у ред.
    /// наказу від 22.02.2022 № 51), гр. А/Б of the form, at the lowest level (Роз'яснення Держстату
    /// щодо форми № 9-ЗЕЗ, розд. II п. 3). Set per item, by the kind of service actually supplied.
    // protected: the statistical report № 9-ЗЕЗ reads it when it runs; no posting reads it
    #[field(
        protected,
        label = "Код послуги за КЗЕП",
        hint = "Для звіту № 9-ЗЕЗ: F4 — вибір і пошук. Розробка ПЗ на замовлення — 09.02.01, хостинг і підтримка — 09.02.04, ліцензії на розповсюдження ПЗ — 08.02.02",
        visible_when(Condition::field_in(Self::F.kind, &[ItemKind::Service.code()]))
    )]
    pub kzep: Option<Code<KzepCatalog>>,
    /// The kind of a nonresident's service on which the recipient charges VAT at 7 % (п. 208.2,
    /// абз. 4–6 пп. «в» п. 193.1 ПКУ), as the core norm list `vat_nonresident_reduced_services`
    /// names it on a date (`engine::vat::recipient_rate`).
    // posting_input: the VAT the recipient charges on a nonresident's service (`vat::rates`)
    #[field(
        posting_input,
        label = "Послуга за ставкою 7 % (п. 208.2 ПКУ)",
        visible_when(Condition::field_in(Self::F.kind, &[ItemKind::Service.code()]))
    )]
    pub reduced_service: Option<ReducedService>,
    // posting_input: besides filling drafts, it is the price at which `retail_sales_report` posting
    // receives a return when there is no stock to average
    #[field(posting_input, label = "Типова ціна")]
    pub default_price: Option<Price>,
    // protected: the search, the print, the import of the Z-reports find the item by it
    #[field(protected, label = "Артикул", summary)]
    pub sku: Option<String>,
    /// The name in the forms printed in English.
    // protected: the forms printed in English
    #[field(
        protected,
        label = "Найменування англійською",
        hint = "Для рахунків і актів англійською, наприклад «Custom software development services»"
    )]
    pub name_en: Option<String>,
    // posting_input: the norms of the natural loss of a write-off (`natural_loss`)
    #[field(
        posting_input,
        label = "Штучний або фасований товар",
        default_value(json!(false)),
        hint = "Не підлягає нормам природного убутку (п. 7 Інструкції до наказу Мінторгу СРСР № 88)"
    )]
    pub packaged: bool,
}

/// The field classes of the item card ([`ItemData`]). Extension fields join them when they are
/// registered (`Of<Item>`).
pub(crate) fn register_field_classes(app: &mut crate::app::AppBuilder) {
    const { assert!(<ItemData as FieldSet>::CLASSIFIED) };
    let mut classes = Vec::new();
    <ItemData as FieldSet>::field_classes(&mut classes);
    app.card_field_classes(ITEM, "engine", classes);
}

type Ids = <ItemData as FieldSet>::Ids;
const FIELDS: Ids = <ItemData as FieldSet>::F;

/// The stock service (`engine::stock`) owns the accounts of an item by its kind; the old path
/// `core_catalogs::item_accounts` is kept.
pub use crate::accounting::stock::accounts::{ItemAccounts, item_accounts};

pub(super) struct ItemCatalog;

impl CatalogType for ItemCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        let f = FIELDS;
        CatalogTypeMeta::of(ITEM, "Номенклатура", "Номенклатура")
            .search_by(&["code", "name", f.sku.name(), f.uktzed.name()])
            .hierarchical()
            .data_of::<ItemData>()
            // Semantic groups of fields (`FieldMeta::facet`, see «Групи реквізитів і позначки
            // полів» in the module guide). These are the core fields; a module that adds fields to
            // the item (`CatalogExtension`) puts them into these groups or its own.
            .facet("Облік", &[f.stock_account.name(), f.packaged.name()])
            .facet(
                "Податки",
                &[
                    f.uktzed.name(),
                    f.imei_per_unit.name(),
                    f.dkpp.name(),
                    f.imported.name(),
                    f.vat_rate.name(),
                    f.vat_benefit_code.name(),
                ],
            )
            .facet("Ціни", &[f.default_price.name()])
            .facet("Коди статистики", &[f.kzep.name()])
    }
}

/// Item card invariants, checked on its data read as a draft (the platform runs them with the
/// generic card checks, leaving out the values those checks reject): the УКТЗЕД / ДКПП codes, the
/// VAT benefit, a service's КЗЕП, and the stock account by kind.
impl CatalogInvariants for Item {
    type Reading = CardDraft<Item>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let item = &card.item;
        if item.is_group {
            return Ok(());
        }
        let f = FIELDS;
        let kind = ItemKind::of(item)?;
        let d = &card.data;
        // ДКПП: groups of digits separated by dots (or a dash before the last group).
        let dkpp_ok =
            |code: &str| code.split(['.', '-']).all(digits) && code.split(['.', '-']).count() <= 6;
        if let Some(code) = d.uktzed.as_deref() {
            // A service may still carry its ДКПП in `uktzed` (data of earlier versions).
            let ok = if kind == ItemKind::Service {
                dkpp_ok(code)
            } else {
                digits(code) && (4..=10).contains(&code.len())
            };
            if !ok {
                errors.push(data_error(
                    f.uktzed,
                    "Код УКТ ЗЕД має містити 4–10 цифр, код ДКПП — групи цифр через крапку",
                ));
            }
        }
        if let Some(dkpp) = d.dkpp.as_deref()
            && !dkpp_ok(dkpp)
        {
            errors.push(data_error(
                f.dkpp,
                "Код ДКПП має складатися з груп цифр через крапку (наприклад, 62.01.11)",
            ));
        }
        if let Some(benefit) = d.vat_benefit_code.as_deref() {
            if !digits_n(benefit, 8) {
                errors.push(data_error(
                    f.vat_benefit_code,
                    "Код пільги з ПДВ має містити 8 цифр",
                ));
            } else if !crate::accounting::vat::is_vat_benefit_code(benefit) {
                // Графа 9 ПН і графа 3 т. 2 Д4 — код Довідника пільг (Порядок № 1307 п. 16 пп. 7)
                errors.push(data_error(
                    f.vat_benefit_code,
                    "Код пільги з ПДВ має бути з Довідника податкових пільг ДПС (група 1406…) або умовний 99999999 (Порядок № 1307, п. 16 пп. 7)",
                ));
            } else if d.vat_rate != Some(VatRate::Exempt) {
                errors.push(data_error(
                    f.vat_benefit_code,
                    "Код пільги заповнюється лише для ставки «Звільнено від ПДВ»",
                ));
            }
        }
        if let Some(kzep) = d
            .kzep
            .as_ref()
            .map(|c| c.code().trim())
            .filter(|c| !c.is_empty())
        {
            if kind != ItemKind::Service {
                errors.push(data_error(
                    f.kzep,
                    "Код КЗЕП вказують лише для номенклатури виду «Послуга»",
                ));
            } else if let Some(problem) = super::kzep::kzep_code_problem(ctx, kzep)? {
                errors.push(data_error(f.kzep, problem));
            }
        }
        if let Some(stock) = d
            .stock_account
            .as_ref()
            .map(|a| a.code().trim())
            .filter(|a| !a.is_empty())
        {
            if !kind.is_stock() {
                errors.push(data_error(
                    f.stock_account,
                    "Послуга не має рахунку обліку запасу",
                ));
            } else {
                let chart = ctx.chart()?;
                match chart.get(stock) {
                    None => errors.push(data_error(
                        f.stock_account,
                        format!("Рахунку {stock} немає в плані рахунків"),
                    )),
                    Some(a) => {
                        let roots = kind.stock_roots();
                        if !roots.iter().any(|r| chart.is_under(stock, r)) {
                            errors.push(data_error(
                                f.stock_account,
                                format!(
                                    "Рахунок {stock} не підходить для виду «{}»: очікується рахунок {}",
                                    kind.label(),
                                    roots.join(" або ")
                                ),
                            ));
                        } else if !chart.is_leaf(stock)
                            || !a.quantitative
                            || a.subconto_index("warehouse").is_none()
                        {
                            errors.push(data_error(
                                f.stock_account,
                                format!(
                                    "Рахунок {stock} має бути субрахунком нижнього рівня з кількісним обліком і аналітикою «Склади»"
                                ),
                            ));
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod phone_codes_tests {
    use super::PHONE_CODES;
    use crate::accounting::norms::keys::VAT_UNIT_CODE_GOODS;
    use crate::accounting::vat::unit_codes::{UnitCodeColumn, UnitCodeGoodsRow};

    /// «IMEI на одиницю» is shown for exactly the phones of the built-in versions of the norm list
    /// `vat_unit_code_goods`: a new version with another code changes the condition of the field.
    #[test]
    fn the_count_of_the_imei_is_shown_for_the_phones_of_the_list() {
        let data = crate::norm_data!("norms/engine.yaml");
        let mut phones: Vec<String> = Vec::new();
        for b in crate::platform::ledger::norm_data::parse(&data, "engine").unwrap() {
            if b.version.code != VAT_UNIT_CODE_GOODS.code() {
                continue;
            }
            let rows: Vec<UnitCodeGoodsRow> = serde_json::from_str(&b.version.value).unwrap();
            phones.extend(
                rows.into_iter()
                    .filter(|r| r.kind == UnitCodeColumn::Imei)
                    .map(|r| r.code),
            );
        }
        phones.sort();
        phones.dedup();
        assert_eq!(phones, PHONE_CODES);
    }
}
