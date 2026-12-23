//! Seeders of the reference catalogs (idempotent).

use std::marker::PhantomData;

use serde_json::Value;

use super::cash_flow_item::{CASH_FLOW_ITEMS, cash_flow_data};
use super::declarative::{
    CURRENCY, Currency, CurrencyData, ExpenseItemData, ExpenseKind, INCOME_ITEM, IncomeItem,
    IncomeItemData, RECEIVABLE_ITEM, RECEIVABLE_ITEMS, TERM, TERMS, TaxData, UNIT, Unit, UnitData,
};
use super::equity_movement::{EQUITY_MOVEMENT, EQUITY_MOVEMENTS, EquityMovementData};
use crate::acc;
use crate::accounting::chart::{AnyAccount, ChartAccount};
use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::fields::Row;
use crate::kinds::{CashFlowItem, ExpenseItem, Tax};
use crate::typed::{FieldSet, Kind, Ref};

/// Creates an item unless one with this code already exists (idempotent seeding).
use crate::accounting::seeding::ensure_catalog_item as ensure;

pub(super) fn seed(
    ctx: &mut WriteCtx<'_>,
    catalog_type: &str,
    rows: &[(&str, &str, Value)],
) -> Result<()> {
    for (code, name, data) in rows {
        ensure(ctx, catalog_type, code, name, data.clone())?;
    }
    Ok(())
}

/// Seeds the catalogs added later: the full set of cash flow items, equity movements, terms,
/// the articles of the current receivables and the classifiers (tax offices, КВЕД, countries,
/// КЗЕП).
fn seed_spec2_catalogs(ctx: &mut WriteCtx<'_>) -> Result<()> {
    for row in CASH_FLOW_ITEMS {
        ensure(
            ctx,
            <CashFlowItem as Kind>::CODE,
            row.0,
            row.1,
            cash_flow_data(row),
        )?;
    }
    for (code, name, line) in EQUITY_MOVEMENTS {
        let movement = data(EquityMovementData {
            f4_line: (*line).to_string(),
        });
        ensure(ctx, EQUITY_MOVEMENT, code, name, movement)?;
    }
    for (code, name) in TERMS {
        ensure(ctx, TERM, code, name, Value::Object(Row::new()))?;
    }
    // The articles of the current receivables, the second analytics of the reserve 38.
    for (code, name) in RECEIVABLE_ITEMS {
        ensure(ctx, RECEIVABLE_ITEM, code, name, Value::Object(Row::new()))?;
    }
    // The classifiers (КВЕД, countries, КЗЕП, the tax offices) are not seeded: they come with the
    // sets of the reference data pack, applied before the seeders and again when a database is
    // opened and the pack is newer.
    Ok(())
}

/// A predefined item: `(code, name, data)`.
type SeedRow = (&'static str, &'static str, Value);

/// A predefined item of a core catalog («Предопределенные» of 1С): a typed constant
/// (`ExpenseItem::BANK_FEES`) that `find` resolves by the item's stable code, so call sites use no
/// name or code string.
#[repr(transparent)]
pub struct Predefined<K: Kind> {
    code: &'static str,
    _k: PhantomData<fn() -> K>,
}

impl<K: Kind> Clone for Predefined<K> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<K: Kind> Copy for Predefined<K> {}
impl<K: Kind> std::fmt::Debug for Predefined<K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Predefined({}:{})", K::CODE, self.code)
    }
}

impl<K: Kind> Predefined<K> {
    /// The predefined item of the code.
    pub const fn new(code: &'static str) -> Self {
        Predefined {
            code,
            _k: PhantomData,
        }
    }

    /// The stable code of the item.
    pub const fn code(self) -> &'static str {
        self.code
    }

    /// The item, when it exists (the user may have marked it for deletion: it is still found).
    pub fn find(self, ctx: &dyn engine::BoundedReads) -> Result<Option<Ref<K>>> {
        Ok(crate::accounting::seeding::seeded(ctx, K::CODE, self.code)?.map(Ref::new))
    }
}

/// The predefined currencies (ISO 4217).
impl Currency {
    /// The national currency ([`crate::platform::ledger::info::UAH`], `meta.model.nationalCurrency`).
    pub const UAH: Predefined<Currency> = Predefined::new(crate::platform::ledger::info::UAH);
    pub const USD: Predefined<Currency> = Predefined::new("USD");
    pub const EUR: Predefined<Currency> = Predefined::new("EUR");
}

/// The predefined units of measure (codes of the program, КСПОВО in the data).
impl Unit {
    pub const PCS: Predefined<Unit> = Predefined::new("pcs");
    pub const KG: Predefined<Unit> = Predefined::new("kg");
    pub const L: Predefined<Unit> = Predefined::new("l");
    pub const SERVICE: Predefined<Unit> = Predefined::new("service");
}

/// The predefined taxes and levies.
impl Tax {
    pub const PDFO: Predefined<Tax> = Predefined::new("pdfo");
    pub const MILITARY_LEVY: Predefined<Tax> = Predefined::new("military_levy");
    pub const ESV: Predefined<Tax> = Predefined::new("esv");
    pub const VAT: Predefined<Tax> = Predefined::new("vat");
    pub const PROFIT_TAX: Predefined<Tax> = Predefined::new("profit_tax");
}

/// The predefined expense items.
impl ExpenseItem {
    pub const MATERIALS: Predefined<ExpenseItem> = Predefined::new("materials");
    pub const SALARY: Predefined<ExpenseItem> = Predefined::new("salary");
    pub const ESV: Predefined<ExpenseItem> = Predefined::new("esv");
    pub const DEPRECIATION: Predefined<ExpenseItem> = Predefined::new("depreciation");
    pub const RENT: Predefined<ExpenseItem> = Predefined::new("rent");
    pub const UTILITIES: Predefined<ExpenseItem> = Predefined::new("utilities");
    /// «Банківські послуги»: the default expense item of a bank fee.
    pub const BANK_FEES: Predefined<ExpenseItem> = Predefined::new("bank_fees");
    pub const BUSINESS_TRIP: Predefined<ExpenseItem> = Predefined::new("business_trip");
    /// «Добові»: the per diem of a business trip, the default per diem item of an advance report,
    /// kept apart from the fares and lodging of «Відрядження», because № 1-підприємництво counts
    /// the per diem in ряд. 491, not in гр. 6 (бланк № 202, Роз'яснення від 10.07.2025 розд. V
    /// п. 6).
    pub const PER_DIEM: Predefined<ExpenseItem> = Predefined::new("per_diem");
    pub const DELIVERY: Predefined<ExpenseItem> = Predefined::new("delivery");
    pub const ADVERTISING: Predefined<ExpenseItem> = Predefined::new("advertising");
    pub const COST_OF_SALES: Predefined<ExpenseItem> = Predefined::new("cost_of_sales");
    pub const FX_LOSS: Predefined<ExpenseItem> = Predefined::new("fx_loss");
    pub const INVENTORY_WRITEDOWN: Predefined<ExpenseItem> =
        Predefined::new(crate::accounting::seeding::INVENTORY_WRITEDOWN_ITEM);
    pub const SHORTAGE: Predefined<ExpenseItem> = Predefined::new("shortage");
    pub const ASSET_DISPOSAL: Predefined<ExpenseItem> = Predefined::new("asset_disposal");
    pub const PROFIT_TAX: Predefined<ExpenseItem> = Predefined::new("profit_tax");
    pub const OTHER: Predefined<ExpenseItem> = Predefined::new("other");
    /// «Природний убуток у межах норм» (seeded by the modules that write off stock).
    pub const NATURAL_LOSS: Predefined<ExpenseItem> =
        Predefined::new(crate::accounting::seeding::NATURAL_LOSS_ITEM);
}

/// The predefined income items.
impl IncomeItem {
    pub const SALES: Predefined<IncomeItem> = Predefined::new("sales");
    pub const FX_GAIN: Predefined<IncomeItem> = Predefined::new("fx_gain");
    pub const CURRENCY_SALE: Predefined<IncomeItem> = Predefined::new("currency_sale");
    pub const ASSET_SALE: Predefined<IncomeItem> = Predefined::new("asset_sale");
    pub const SURPLUS: Predefined<IncomeItem> = Predefined::new("surplus");
    pub const OTHER: Predefined<IncomeItem> = Predefined::new("other");
    /// «Відшкодування раніше списаних активів» (seeded by the modules that write off stock).
    pub const LOSS_RECOVERY: Predefined<IncomeItem> =
        Predefined::new(crate::accounting::seeding::LOSS_RECOVERY_ITEM);
}

/// A card's data as JSON: the structure written over an empty row.
fn data<D: FieldSet>(d: D) -> Value {
    let mut row = Row::new();
    d.write(&mut row);
    Value::Object(row)
}

fn currency(
    c: Predefined<Currency>,
    name: &'static str,
    numeric: &str,
    full: &str,
    short: &str,
) -> SeedRow {
    (
        c.code(),
        name,
        data(CurrencyData {
            numeric_code: Some(numeric.into()),
            full_name: Some(full.into()),
            short_name: Some(short.into()),
        }),
    )
}

fn unit(
    u: Predefined<Unit>,
    name: &'static str,
    kspovo: Option<kernel::Kspovo>,
    full: &str,
) -> SeedRow {
    (
        u.code(),
        name,
        data(UnitData {
            kspovo,
            full_name: Some(full.into()),
            name_en: None,
        }),
    )
}

/// A tax with the account of its settlements: an account of the chart with the analytics «Податок»
/// (641, 642, 651).
fn tax(
    t: Predefined<Tax>,
    name: &'static str,
    account: ChartAccount<(Option<Tax>,)>,
    budget_code: &str,
) -> SeedRow {
    (
        t.code(),
        name,
        data(TaxData {
            account: account.account(),
            budget_code: Some(budget_code.into()),
            payee_name: None,
            payee_code: None,
            payee_iban: None,
        }),
    )
}

fn expense(
    e: Predefined<ExpenseItem>,
    name: &'static str,
    account: AnyAccount,
    kind: ExpenseKind,
    cost_element: Option<AnyAccount>,
) -> SeedRow {
    (
        e.code(),
        name,
        data(ExpenseItemData {
            account: Some(account.account()),
            kind: Some(kind),
            cost_element: cost_element.map(AnyAccount::account),
        }),
    )
}

fn income(i: Predefined<IncomeItem>, name: &'static str, account: AnyAccount) -> SeedRow {
    (
        i.code(),
        name,
        data(IncomeItemData {
            account: Some(account.account()),
        }),
    )
}

/// The predefined items of the reference catalogs of the core, `(catalog, [(code, name,
/// data)])` in seeding order: currencies, units, taxes, expense and income items. Their codes
/// belong to the core ([`seeded_item_codes`]).
fn core_items() -> Vec<(&'static str, Vec<SeedRow>)> {
    use ExpenseKind::{Admin, Other, Selling};
    vec![
        (
            CURRENCY,
            vec![
                currency(Currency::UAH, "Гривня", "980", "Українська гривня", "грн"),
                currency(Currency::USD, "Долар США", "840", "Долар США", "дол. США"),
                currency(Currency::EUR, "Євро", "978", "Євро", "євро"),
            ],
        ),
        (
            UNIT,
            vec![
                unit(Unit::PCS, "шт", Some(kernel::Kspovo::PIECE), "штука"),
                unit(Unit::KG, "кг", Some(kernel::Kspovo::KILOGRAM), "кілограм"),
                unit(Unit::L, "л", Some(kernel::Kspovo::LITRE), "літр"),
                // КСПОВО (ДК 011-96) has no unit «послуга»: графа 4 of the tax invoice takes the
                // name from the primary documents, «графа 5 не заповнюється» (Порядок № 1307,
                // п. 16 пп. 3).
                unit(Unit::SERVICE, "послуга", None, "послуга"),
            ],
        ),
        (
            <Tax as Kind>::CODE,
            vec![
                tax(Tax::PDFO, "ПДФО", acc::TAXES, "11010100"),
                // Named by its payer, like the other three military levy items (`mod-fop`): the tax
                // agent withholds it from the income of individuals (п. 16¹ підрозд. 10 розд. XX
                // ПКУ, пп. 1.2, 1.4; 11011000 for the payers not on the simplified system).
                tax(
                    Tax::MILITARY_LEVY,
                    MILITARY_LEVY_NAME,
                    acc::MANDATORY_PAYMENTS,
                    "11011000",
                ),
                tax(Tax::ESV, "ЄСВ", acc::SOCIAL_SECURITY, "71040000"),
                // 14060100 «Податок на додану вартість з вироблених в Україні товарів (робіт,
                // послуг)» is the code in the Класифікація доходів бюджету (наказ Мінфіну від
                // 14.01.2011 № 11). 14010100 was excluded by наказ Мінфіну від 05.01.2016 № 2
                // (unverified: check on zakon.rada.gov.ua), and the list of ГУ ДПС у м. Києві has
                // only 14060100.
                tax(Tax::VAT, "ПДВ", acc::TAXES, VAT_BUDGET_CODE),
                tax(
                    Tax::PROFIT_TAX,
                    "Податок на прибуток",
                    acc::TAXES,
                    "11021000",
                ),
            ],
        ),
        (
            <ExpenseItem as Kind>::CODE,
            vec![
                expense(
                    ExpenseItem::MATERIALS,
                    "Матеріальні витрати",
                    acc::ADMINISTRATIVE_EXPENSES.any(),
                    Admin,
                    Some(acc::RAW_MATERIAL_COSTS.any()),
                ),
                expense(
                    ExpenseItem::SALARY,
                    "Заробітна плата",
                    acc::ADMINISTRATIVE_EXPENSES.any(),
                    Admin,
                    Some(acc::SALARIES.any()),
                ),
                expense(
                    ExpenseItem::ESV,
                    "Єдиний соціальний внесок",
                    acc::ADMINISTRATIVE_EXPENSES.any(),
                    Admin,
                    Some(acc::SOCIAL_SECURITY_CONTRIBUTIONS.any()),
                ),
                expense(
                    ExpenseItem::DEPRECIATION,
                    "Амортизація",
                    acc::ADMINISTRATIVE_EXPENSES.any(),
                    Admin,
                    Some(acc::FIXED_ASSET_AMORTIZATION.any()),
                ),
                expense(
                    ExpenseItem::RENT,
                    "Оренда",
                    acc::ADMINISTRATIVE_EXPENSES.any(),
                    Admin,
                    Some(acc::OTHER_OPERATING_COSTS.any()),
                ),
                expense(
                    ExpenseItem::UTILITIES,
                    "Комунальні послуги",
                    acc::ADMINISTRATIVE_EXPENSES.any(),
                    Admin,
                    Some(acc::OTHER_OPERATING_COSTS.any()),
                ),
                expense(
                    ExpenseItem::BANK_FEES,
                    "Банківські послуги",
                    acc::ADMINISTRATIVE_EXPENSES.any(),
                    Admin,
                    Some(acc::OTHER_OPERATING_COSTS.any()),
                ),
                expense(
                    ExpenseItem::BUSINESS_TRIP,
                    "Відрядження",
                    acc::ADMINISTRATIVE_EXPENSES.any(),
                    Admin,
                    Some(acc::OTHER_OPERATING_COSTS.any()),
                ),
                expense(
                    ExpenseItem::PER_DIEM,
                    "Добові",
                    acc::ADMINISTRATIVE_EXPENSES.any(),
                    Admin,
                    Some(acc::OTHER_OPERATING_COSTS.any()),
                ),
                expense(
                    ExpenseItem::DELIVERY,
                    "Доставка",
                    acc::SELLING_EXPENSES.any(),
                    Selling,
                    Some(acc::OTHER_OPERATING_COSTS.any()),
                ),
                expense(
                    ExpenseItem::ADVERTISING,
                    "Реклама",
                    acc::SELLING_EXPENSES.any(),
                    Selling,
                    Some(acc::OTHER_OPERATING_COSTS.any()),
                ),
                expense(
                    ExpenseItem::COST_OF_SALES,
                    "Собівартість реалізації",
                    acc::COST_OF_GOODS_SOLD.any(),
                    Other,
                    None,
                ),
                expense(
                    ExpenseItem::FX_LOSS,
                    "Втрати від курсових різниць",
                    acc::OPERATING_EXCHANGE_LOSSES.any(),
                    Other,
                    Some(acc::OTHER_OPERATING_COSTS.any()),
                ),
                expense(
                    ExpenseItem::INVENTORY_WRITEDOWN,
                    "Уцінка запасів до чистої вартості реалізації",
                    acc::INVENTORY_IMPAIRMENT.any(),
                    Other,
                    None,
                ),
                expense(
                    ExpenseItem::SHORTAGE,
                    "Нестачі і втрати",
                    acc::SHORTAGES_AND_SPOILAGE.any(),
                    Other,
                    Some(acc::OTHER_OPERATING_COSTS.any()),
                ),
                expense(
                    ExpenseItem::ASSET_DISPOSAL,
                    "Списання необоротних активів",
                    acc::NONCURRENT_ASSET_WRITE_OFF.any(),
                    Other,
                    None,
                ),
                expense(
                    ExpenseItem::PROFIT_TAX,
                    "Податок на прибуток",
                    acc::INCOME_TAX_ORDINARY.any(),
                    Other,
                    None,
                ),
                expense(
                    ExpenseItem::OTHER,
                    "Інші витрати",
                    acc::OTHER_OPERATING_EXPENSE_ITEMS.any(),
                    Other,
                    Some(acc::OTHER_OPERATING_COSTS.any()),
                ),
            ],
        ),
        (
            INCOME_ITEM,
            vec![
                income(
                    IncomeItem::SALES,
                    "Дохід від реалізації",
                    acc::REVENUE_GOODS.any(),
                ),
                income(
                    IncomeItem::FX_GAIN,
                    "Дохід від курсових різниць",
                    acc::OPERATING_EXCHANGE_GAINS.any(),
                ),
                income(
                    IncomeItem::CURRENCY_SALE,
                    "Дохід від купівлі-продажу валюти",
                    acc::CURRENCY_TRADING_INCOME.any(),
                ),
                // Продаж необоротних активів (рах. 712, форма № 3 рядок 3205); «інші оборотні
                // активи» — стаття `current_assets_sale` модуля «Торгівля».
                income(
                    IncomeItem::ASSET_SALE,
                    "Дохід від реалізації необоротних активів",
                    acc::OTHER_CURRENT_ASSET_SALES_INCOME.any(),
                ),
                income(
                    IncomeItem::SURPLUS,
                    "Оприбуткування лишків",
                    acc::OTHER_OPERATING_INCOME_ITEMS.any(),
                ),
                income(
                    IncomeItem::OTHER,
                    "Інші доходи",
                    acc::OTHER_OPERATING_INCOME_ITEMS.any(),
                ),
            ],
        ),
    ]
}

/// The codes of the predefined items of the core catalogs, as `(catalog, code)`: the reference
/// items above plus the cash flow items, equity movements and terms. A module names them to find a
/// core item (`seeded(ctx, "expense_item", "business_trip")`); the coupling metric counts them as
/// codes of the core (`ownership.json`).
pub fn seeded_item_codes() -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&'static str, &'static str)> = core_items()
        .into_iter()
        .flat_map(|(catalog, rows)| rows.into_iter().map(move |(code, _, _)| (catalog, code)))
        .collect();
    out.extend(
        CASH_FLOW_ITEMS
            .iter()
            .map(|row| (<CashFlowItem as Kind>::CODE, row.0)),
    );
    out.extend(
        EQUITY_MOVEMENTS
            .iter()
            .map(|(code, _, _)| (EQUITY_MOVEMENT, *code)),
    );
    out.extend(TERMS.iter().map(|(code, _)| (TERM, *code)));
    out.extend(
        RECEIVABLE_ITEMS
            .iter()
            .map(|(code, _)| (RECEIVABLE_ITEM, *code)),
    );
    out.extend(crate::accounting::vat::balance_kind::Kind643::ALL.map(|k| {
        (
            crate::accounting::vat::balance_kind::VAT_BALANCE_KIND,
            k.code(),
        )
    }));
    out
}

/// The name of the core item of the military levy (for the tax agent).
const MILITARY_LEVY_NAME: &str = "Військовий збір з доходів фізичних осіб";

/// The budget revenue classification code for VAT on goods produced in Ukraine (наказ Мінфіну від
/// 14.01.2011 № 11; the code in force since 2016).
pub const VAT_BUDGET_CODE: &str = "14060100";

/// Seeder of reference catalogs: currencies, units, taxes, expense/income/cash-flow items,
/// equity movements, terms of provisions and tax offices.
pub(crate) fn seed_catalogs(ctx: &mut WriteCtx<'_>) -> Result<()> {
    for (catalog, rows) in core_items() {
        seed(ctx, catalog, &rows)?;
    }
    seed_spec2_catalogs(ctx)?;
    // «Вид залишку ПДВ», the third analytics of 643
    crate::accounting::vat::balance_kind::ensure_items(ctx)?;
    Ok(())
}
