//! `opening_balance` — Введення залишків.
//!
//! The document is a struct: the tabs «Залишки по рахунках» ([`AccountLine`]), «Товари»
//! ([`StockLine`]), «Розрахунки з контрагентами» ([`SettlementLine`]) and «Грошові кошти»
//! ([`CashLine`]) are [`OpeningBalanceTables`]; the metadata of the form is generated from them.
//! The tabs that modules add for their registers ([`super::opening_contributor`]) are separate
//! table parts, which their contributors read as rows of «Залишки по рахунках».

use crate::InteractiveReads;
use crate::acc;
use kernel::{Amount, CurAmount, Qty};
use serde_json::json;

use super::opening_contributor::{account_rows, contributed_rows};
use super::{OPENING_ACCOUNT, STOCK_ACCOUNT_TEXT, currency_of_code, leaf, path, row_msg};
use crate::accounting::cash::HolderKind;
use crate::accounting::settlements::Side as DebtSide;
use crate::accounts::Chart;
use crate::analytics::Analytics;
use crate::core_catalogs::{ContractData, PURCHASE_CONTRACTS, SALE_CONTRACTS, STOCK_ITEM_KINDS};
use crate::document::{DocChecks, Document, DocumentType, MovementSet, Phase};
use crate::error::{Error, FieldError, Result};
use crate::fields::Row;
use crate::gl::GlEntry;
use crate::kinds::{BankAccount, CashDesk, Contract, Counterparty, Currency, Item, Warehouse};
use crate::meta::{ChoiceParam, DocumentTypeMeta, FieldMeta, PartyMeta, PartyRole};
use crate::notice::{EngineRecordNotice, Notice};
use crate::posting::PostingCtx;
use crate::posting::PostingReads;
use crate::register_side::{
    Place, RegisterAccounts, RowProblem, Side, SideFields, fill_contract, register_movement,
    row_subs, side_problems,
};
use crate::registers::RegMovement;
use crate::tax_profile::TaxProfileReadExt;
use crate::typed::{
    Account, DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldEnum, FieldId,
    FieldSet, Kind, NoFields, Ref, SubcontoValue, TableId, TableSet, TypedRow,
};
use crate::vat::VatEvent;

crate::document_kind!(
    /// «Введення залишків».
    pub OpeningBalance = super::opening_contributor::OPENING_BALANCE
);
crate::typed_document!(
    OpeningBalance => header = NoFields, tables = OpeningBalanceTables, totals = OpeningBalanceTotals
);

/// A row of «Залишки по рахунках»: an account with its subconto and its balance. The rows of the
/// module tabs have the same shape once their contributor reads them
/// (`OpeningContributor::account_row`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AccountLine {
    #[field(label = "Рахунок", choice(leaf()))]
    pub account: Account,
    #[field(label = "Аналітика 1", ctor = subconto(Self::F.account, 1))]
    pub sub1: Option<SubcontoValue>,
    #[field(label = "Аналітика 2", ctor = subconto(Self::F.account, 2))]
    pub sub2: Option<SubcontoValue>,
    #[field(label = "Аналітика 3", ctor = subconto(Self::F.account, 3))]
    pub sub3: Option<SubcontoValue>,
    #[field(label = "Сальдо Дт", default)]
    pub dr: Amount,
    #[field(label = "Сальдо Кт", default)]
    pub cr: Amount,
    #[field(label = "Кількість")]
    pub qty: Option<Qty>,
    #[field(label = "Валюта")]
    pub currency: Option<Ref<Currency>>,
    /// The balance in the currency of the row ([`AccountLine::currency`]).
    #[field(label = "Сума у валюті", currency_of = Self::F.currency)]
    pub cur_amount: Option<CurAmount>,
    /// The «Аналітика» block of the row: the work in progress on 23 by cost objects as of the date
    /// the books start (НП(С)БО 9 п. 6), and values of the organization's types where its rules
    /// allow them.
    #[field(label = "Аналітика", analytics_of(Self::F.account))]
    pub analytics: Option<Analytics>,
}

/// The prefix of the subconto fields of «Залишки по рахунках» (`sub1…3`: the platform names the
/// field of a problem of a side by it, `SideFields::prefix`).
const SUB_PREFIX: &str = "sub";

impl AccountLineDraft {
    /// The account (`""` if blank).
    fn account_code(&self) -> &str {
        // saturate: a row without an account has a blank code (the row check rejects it)
        self.account.as_ref().map_or("", Account::code)
    }

    /// The subconto, as stored.
    fn subs(&self) -> [Option<String>; 3] {
        [&self.sub1, &self.sub2, &self.sub3].map(|v| v.as_ref().map(SubcontoValue::text))
    }
}

/// A row of «Товари».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct StockLine {
    #[field(label = "Склад")]
    pub warehouse: Ref<Warehouse>,
    #[field(
        label = "Номенклатура",
        choice(ChoiceParam::values("kind", STOCK_ITEM_KINDS).message(
            "Поле «{field}»: «{value}» — послуга, залишки вводяться лише для запасів",
        ))
    )]
    pub item: Ref<Item>,
    #[field(label = "Кількість", meta = balance_qty)]
    pub qty: Qty,
    #[field(label = "Сума", meta = balance_amount)]
    pub amount: Amount,
    /// Inventory is kept on quantitative sub-accounts (Інструкція № 291). A blank account takes the
    /// stock account of the item by the rule of the core (`stock::item_accounts`: its kind or its
    /// own account), filled in by `fill`; otherwise a «typical» 281 would stand in every row before
    /// the item is chosen, and materials and products would be posted to 281.
    #[field(
        label = "Рахунок",
        choice(ChoiceParam::value("$leaf", json!(true)).message(STOCK_ACCOUNT_TEXT)),
        choice(ChoiceParam::value("$quantitative", json!(true)).message(STOCK_ACCOUNT_TEXT)),
        fill_from(Self::F.item, "stockAccount")
    )]
    pub account: Option<Account>,
}

/// What a row of balances with no amount asks for: a blank amount is not «no balance», which is
/// entered as 0 (such a row posts nothing).
pub const BLANK_BALANCE: &str = "вкажіть суму або 0, якщо залишку немає";

/// [`BLANK_BALANCE`] of a row of the stock.
pub const BLANK_STOCK: &str = "вкажіть кількість і суму або 0, якщо залишку немає";

/// The amount of a balance: left blank, it asks for 0 where there is no balance.
fn balance_amount(f: FieldMeta) -> FieldMeta {
    f.when_blank(BLANK_BALANCE)
}

/// The quantity of a balance: left blank, it asks for 0 where there is no stock.
fn balance_qty(f: FieldMeta) -> FieldMeta {
    f.when_blank("вкажіть кількість або 0, якщо залишку немає")
}

/// Whether there is no balance in `amount` (blank or zero).
fn none(amount: Option<Amount>) -> bool {
    amount.is_none_or(|a| a.is_zero())
}

impl AccountLineDraft {
    /// Whether the row has no balance: nothing to post.
    fn is_zero(&self) -> bool {
        none(self.dr)
            && none(self.cr)
            && none(self.cur_amount.map(CurAmount::amount))
            && self.qty.is_none_or(|q| q.is_zero())
    }
}

impl StockLineDraft {
    /// Whether the row has no stock: nothing to post.
    fn is_zero(&self) -> bool {
        none(self.amount) && self.qty.is_none_or(|q| q.is_zero())
    }
}

impl SettlementLineDraft {
    /// Whether the row has neither a debt nor an advance: nothing to post.
    fn is_zero(&self) -> bool {
        none(self.amount) && none(self.vat_amount) && none(self.cur_amount.map(CurAmount::amount))
    }
}

impl CashLineDraft {
    /// Whether the row has no money: nothing to post.
    fn is_zero(&self) -> bool {
        none(self.amount) && none(self.cur_amount.map(CurAmount::amount))
    }
}

/// The side of a settlement balance: whether the counterparty is our customer (it owes us, 36x;
/// advances received, 681) or our supplier (we owe it, 63x; advances issued, 371). These are the
/// codes of the `side` dimension of `settlements` ([`DebtSide`]).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpeningSide {
    #[value(code = "CUSTOMER", label = "Покупець")]
    Customer,
    #[value(code = "SUPPLIER", label = "Постачальник")]
    Supplier,
}

impl OpeningSide {
    /// The side of the register `settlements`.
    pub fn side(self) -> DebtSide {
        match self {
            OpeningSide::Customer => DebtSide::Customer,
            OpeningSide::Supplier => DebtSide::Supplier,
        }
    }
}

/// The side code of a row (`""` if blank, as the getter reads it).
fn side_code(side: Option<OpeningSide>) -> &'static str {
    // saturate: a row without a side has a blank code (the getter reads it as blank)
    side.map_or("", |s| s.side().code())
}

/// The counterparty of a settlement row: the deal party, the buyer of a customer row, the
/// supplier of a supplier row.
fn settlement_party(f: FieldMeta) -> FieldMeta {
    f.party(
        PartyMeta::by_row_field(SettlementLine::F.side.name())
            .on(OpeningSide::Customer.code(), PartyRole::BUYER)
            .on(OpeningSide::Supplier.code(), PartyRole::SUPPLIER)
            .settles(),
    )
}

/// A row of «Розрахунки з контрагентами».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SettlementLine {
    /// The deal party of the row: the buyer or the supplier by the side of the row
    /// (`PartyMeta::by_row_field`).
    #[field(
        label = "Контрагент",
        fill_from(Self::F.contract, "counterparty"),
        meta = settlement_party
    )]
    pub counterparty: Ref<Counterparty>,
    /// Договір — між сторонами (ЦКУ ст. 626): контрагент рядка, вид за стороною. Derived: the
    /// «Основний договір» of the counterparty on the side of the row until the accountant chooses
    /// another; never «the only contract» of the counterparty.
    #[field(
        label = "Договір",
        derived(
            crate::accounting::settlements::main_contract::MAIN_CONTRACT_OF_SIDE,
            &["counterparty", "side"]
        ),
        choice(
            ChoiceParam::field("counterparty", Self::F.counterparty.name())
                .message("Договір укладено з іншим контрагентом")
        ),
        choice(ChoiceParam::map(
            "kind",
            Self::F.side.name(),
            &[
                (OpeningSide::Customer.code(), SALE_CONTRACTS),
                (OpeningSide::Supplier.code(), PURCHASE_CONTRACTS),
            ],
        ))
    )]
    pub contract: Option<Ref<Contract>>,
    #[field(label = "Сторона")]
    pub side: OpeningSide,
    /// Positive for a debt, negative for an advance.
    #[field(
        label = "Сума, грн",
        hint = "Додатна — борг (нам винні / ми винні), від'ємна — аванс",
        meta = balance_amount
    )]
    pub amount: Amount,
    #[field(label = "ПДВ", default)]
    pub vat_amount: Amount,
    /// The tax invoice on an advance received before the start of accounting, drawn up in the
    /// previous program (п. 187.1 «а», 201.1 ПКУ): its rate, date and number. A shipment that takes
    /// the advance at another rate needs a calculation of adjustment with the code 104 to it
    /// (п. 192.1 ПКУ; Порядок № 1307 п. 21, 23), which the program draws up from these details.
    /// Only an advance of a buyer (a negative amount of the side «Покупець»).
    #[field(
        label = "Ставка ПДВ авансу",
        hint = "Аванс покупця: ставка ПН на аванс, складеної в попередній програмі (20, 7, 14, «Звільнено» …). Порожньо — програма визначить 20 / 14 / 7 % за сумою ПДВ"
    )]
    pub advance_vat_rate: Option<crate::vat::VatRate>,
    #[field(
        label = "Номер ПН на аванс",
        hint = "Аванс покупця: порядковий номер ПН на аванс у ЄРПН (попередня програма) — для розрахунку коригування до неї"
    )]
    pub advance_invoice_number: Option<String>,
    #[field(
        label = "Дата ПН на аванс",
        hint = "Аванс покупця: дата складання ПН на аванс (попередня програма)"
    )]
    pub advance_invoice_date: Option<kernel::Date>,
    /// The columns of the row of that tax invoice that the adjustment takes out with «−» (Порядок
    /// № 1307 п. 23: «у кожній графі»): its number (1 by default), columns 2–7.
    #[field(
        label = "№ рядка ПН на аванс",
        plain,
        hint = "Аванс покупця: номер рядка ПН на аванс, що коригуватиметься (порожньо — 1)"
    )]
    pub advance_invoice_line: Option<i64>,
    #[field(
        label = "Опис рядка ПН на аванс",
        hint = "Аванс покупця: графа 2 ПН на аванс (опис попередньої оплати)"
    )]
    pub advance_invoice_description: Option<String>,
    #[field(
        label = "Код УКТ ЗЕД / ДКПП рядка ПН на аванс",
        hint = "Аванс покупця: код товару чи послуги в рядку ПН на аванс"
    )]
    pub advance_invoice_uktzed: Option<String>,
    #[field(label = "Одиниця рядка ПН на аванс")]
    pub advance_invoice_unit: Option<Ref<crate::core_catalogs::Unit>>,
    #[field(label = "Кількість у рядку ПН на аванс")]
    pub advance_invoice_qty: Option<Qty>,
    #[field(label = "Ціна без ПДВ у рядку ПН на аванс")]
    pub advance_invoice_price: Option<kernel::Price>,
    /// The currency of the settlements is that of the contract: the choice of the contract
    /// fills it, another one is refused by `validate`.
    #[field(label = "Валюта", fill_from(Self::F.contract, "currency"))]
    pub currency: Option<Ref<Currency>>,
    #[field(label = "Сума у валюті", currency_of = Self::F.currency)]
    pub cur_amount: Option<CurAmount>,
    #[field(
        label = "Рахунок",
        hint = "Порожньо — 361/362/681 або 631/632/371",
        choice(leaf())
    )]
    pub account: Option<Account>,
}

/// The kind of a money row: a bank account or a cash desk (the dimension `kind` of `cash`,
/// [`HolderKind`]).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CashKind {
    #[value(code = "BANK", label = "Банківський рахунок")]
    Bank,
    #[value(code = "CASH", label = "Каса")]
    Cash,
}

impl CashKind {
    pub fn holder(self) -> HolderKind {
        match self {
            CashKind::Bank => HolderKind::Bank,
            CashKind::Cash => HolderKind::Cash,
        }
    }
}

/// A row of «Грошові кошти».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CashLine {
    #[field(label = "Вид")]
    pub kind: CashKind,
    #[field(label = "Банківський рахунок")]
    pub bank_account: Option<Ref<BankAccount>>,
    #[field(label = "Каса")]
    pub cash_desk: Option<Ref<CashDesk>>,
    #[field(label = "Валюта")]
    pub currency: Option<Ref<Currency>>,
    #[field(label = "Сума, грн", meta = balance_amount)]
    pub amount: Amount,
    #[field(label = "Сума у валюті", currency_of = Self::F.currency)]
    pub cur_amount: Option<CurAmount>,
    #[field(
        label = "Рахунок",
        hint = "Порожньо — 311/312 або 301/302",
        choice(leaf())
    )]
    pub account: Option<Account>,
}

/// The table parts of «Введення залишків» (the tabs of the modules follow them,
/// `opening_contributor::add_tabs`).
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct OpeningBalanceTables {
    #[table(label = "Залишки на рахунках")]
    pub accounts: Vec<AccountLine>,
    #[table(label = "Товари")]
    pub stock: Vec<StockLine>,
    #[table(label = "Розрахунки з контрагентами")]
    pub settlements: Vec<SettlementLine>,
    #[table(label = "Грошові кошти")]
    pub cash: Vec<CashLine>,
}

/// The totals of «Введення залишків»: the turnovers of 00 (informative, `recalc`) and the
/// turnover of the document (`total`, the larger of them).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct OpeningBalanceTotals {
    #[field(no_meta)]
    pub dr: Option<Amount>,
    #[field(no_meta)]
    pub cr: Option<Amount>,
    #[field(no_meta)]
    pub difference: Option<Amount>,
    #[field(no_meta)]
    pub total: Option<Amount>,
}

const ACCOUNTS: TableId<AccountLine, OpeningBalanceTables> = OpeningBalanceTables::F.accounts;
const STOCK: TableId<StockLine, OpeningBalanceTables> = OpeningBalanceTables::F.stock;
const SETTLEMENTS: TableId<SettlementLine, OpeningBalanceTables> =
    OpeningBalanceTables::F.settlements;
const CASH: TableId<CashLine, OpeningBalanceTables> = OpeningBalanceTables::F.cash;

/// First-event state of an opening settlement balance that includes VAT (ПКУ п. 187.1): the VAT of
/// a debt was charged on the shipment of the previous period, the VAT of an advance on its payment.
/// The event (dated with the opening document, before the first open period) raises the first-event
/// cover of the contract, so a later payment of the debt, or shipment against the advance, does not
/// produce a second tax invoice (`vat_events`: customer → `out`, supplier → `in`; a debt →
/// `shipment`, an advance → `payment`). The rate is the one in the list `vat_rates`, in force on
/// the opening date, whose VAT share of the amount matches `vatAmount`; otherwise the VAT module
/// infers it from the amounts. A debt is recorded even with zero VAT (an exempt supply, a supplier
/// that is not a VAT payer): the shipment happened before the opening date, so the payment of the
/// debt is not a first event. Such an event has no rate code, because the row does not say whether
/// the supply was exempt, at a zero rate or from a seller who is not a VAT payer; the VAT module
/// reads it as a supply without VAT (`VatRates::undeclared_code`). It needs no tax invoice from the
/// program and is in no line of the return (the shipment was before the books), so this reading
/// changes no amount.
///
/// An advance rate that the accountant gave (`advanceVatRate`: the rate of its tax invoice in the
/// previous program, also «Звільнено» or 0 %) goes with the event as given: the lots of the advance
/// use it to tell an unknown rate from an exemption (`crate::vat::advance_lots::AdvanceRate`).
fn opening_vat_event(
    rates: &crate::accounting::vat::VatRates,
    cp: crate::typed::Ref<crate::kinds::Counterparty>,
    contract: Option<crate::typed::Ref<crate::kinds::Contract>>,
    side: Option<OpeningSide>,
    (amount, vat): (Amount, Amount),
    given: Option<crate::vat::VatRate>,
) -> RegMovement {
    let (gross, vat) = (amount.abs(), vat.abs());
    let rate = match given {
        Some(r) => Some((r, rates.bp(r))),
        None => crate::accounting::vat::VatRate::ALL
            .iter()
            .filter(|r| r.is_taxed() && rates.in_force(r.code()))
            .find(|r| {
                rates
                    .in_gross(**r, kernel::GrossAmount::from_amount(gross))
                    .vat()
                    == vat
            })
            .map(|r| (*r, rates.bp(*r))),
    };
    let direction = match side {
        Some(OpeningSide::Supplier) => "IN",
        Some(OpeningSide::Customer) | None => "OUT",
    };
    let event = if amount.is_negative() {
        "PAYMENT"
    } else {
        "SHIPMENT"
    };
    let attrs = crate::accounting::vat::attrs::VatEventAttrs {
        vat_rate: rate.map(|(r, _)| r),
        doc_type: Some(OpeningBalance::CODE.to_string()),
        ..Default::default()
    };
    VatEvent::new(direction, event)
        .party(cp.id(), contract.map(|c| c.id()))
        .amounts(gross, vat)
        // saturate: no rate found for the VAT of the row: 0 basis points (an amount without VAT)
        .rate_bp(rate.map_or(0, |(_, bp)| bp))
        .attrs(attrs)
        .movement()
}

impl SettlementLineDraft {
    /// The contract, as an identifier.
    fn contract_id(&self) -> Option<kernel::Id> {
        self.contract.map(|c| c.id())
    }

    /// The currency code of the settlement: the currency of its contract (a contract without a
    /// currency is in hryvnias; the register reads `curAmount` in it, `settlements::register`), or
    /// the currency of the row if there is no contract.
    fn currency_code(&self, ctx: &dyn crate::posting::BoundedReads) -> Result<String> {
        match self.contract_id() {
            Some(contract) => crate::accounting::fx::contract_currency(ctx, &contract),
            None => crate::accounting::fx::currency_code(ctx, self.currency.map(|c| c.id())),
        }
    }

    /// The problems with the currency of the row (`(field, text)`): the currency of the row is that
    /// of its contract, a currency row has its amount in the currency with the same sign, and a
    /// hryvnia row has no currency amount that differs from the hryvnia one (Закон № 996-XIV ст. 9
    /// ч. 3; НП(С)БО 21 п. 5, 7 «а», 8 for the same rule of the money holders).
    fn currency_problems(&self, ctx: &dyn PostingReads) -> Result<Vec<(&'static str, String)>> {
        let f = SettlementLine::F;
        let mut out = Vec::new();
        // saturate: a blank row amount counts as zero (the row check rejects it)
        let amount = self.amount.unwrap_or(Amount::ZERO);
        // The number in the currency of the row (`currency_of`).
        // saturate: a blank row currency amount counts as zero (the row check names a currency
        // without one)
        let cur = self.cur_amount.map_or(Amount::ZERO, CurAmount::amount);
        let row_currency = match self.currency {
            Some(c) => Some(crate::accounting::fx::currency_code(ctx, Some(c.id()))?),
            None => None,
        };
        let contract = match self.contract_id() {
            Some(id) => ctx.catalog_item_opt(&id)?,
            None => None,
        };
        let currency = match &contract {
            Some(c) => {
                let code = crate::accounting::fx::currency_of(ctx, c)?;
                if let Some(r) = &row_currency
                    && *r != code
                {
                    out.push((
                        f.currency.name(),
                        format!(
                            "валюта рядка {r} не збігається з валютою договору «{}» ({code})",
                            c.name
                        ),
                    ));
                }
                code
            }
            None => row_currency.unwrap_or_else(|| crate::info::UAH.to_string()),
        };
        if currency != crate::info::UAH {
            if contract.is_none() {
                out.push((
                    f.contract.name(),
                    format!(
                        "розрахунки у валюті {currency} ведуться за договором: вкажіть договір у цій валюті"
                    ),
                ));
            }
            if cur.is_zero() && !amount.is_zero() {
                out.push((f.cur_amount.name(), "вкажіть суму у валюті".to_string()));
            } else if !cur.is_zero() && cur.is_negative() != amount.is_negative() {
                out.push((
                    f.cur_amount.name(),
                    "сума у валюті має той самий знак, що й сума в гривні: додатна — борг, від'ємна — аванс"
                        .to_string(),
                ));
            }
        } else if !cur.is_zero() && cur.abs() != amount.abs() {
            out.push((
                f.cur_amount.name(),
                match &contract {
                    Some(c) => {
                        format!("договір «{}» — у гривні, суму у валюті не вказують", c.name)
                    }
                    None => "розрахунки в гривні: суму у валюті не вказують".to_string(),
                },
            ));
        }
        Ok(out)
    }
}

/// Whether nothing is entered in a row (the «0» of a new row is not entered).
fn blank_row(row: &Row) -> bool {
    row.iter().all(|(name, value)| match value {
        serde_json::Value::Null => true,
        serde_json::Value::String(s) => {
            let s = s.trim();
            let amount = [AccountLine::F.dr.name(), AccountLine::F.cr.name()];
            s.is_empty()
                || (amount.contains(&name.as_str())
                    && s.parse::<Amount>().is_ok_and(|a| a.is_zero()))
        }
        serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::Array(_)
        | serde_json::Value::Object(_) => false,
    })
}

/// The tables of the document read as a draft, a malformed value an error (as the getters read
/// them, `?`).
fn tables(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<OpeningBalanceTablesDraft> {
    OpeningBalanceTables::read_draft_in(
        &doc.tables,
        &crate::typed::Currencies::of(ctx).with_header(&doc.header),
    )
    .strict()
}

/// Введення залишків: GL balances through account `00`, plus stock (with batches),
/// settlements (with their first-event VAT state, see [`opening_vat_event`]) and cash register
/// balances.
pub struct OpeningBalanceType;

impl OpeningBalanceType {
    fn movements(&self, ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<MovementSet> {
        let mut set = MovementSet::new();
        let chart = ctx.chart()?;
        let registers = RegisterAccounts::load(ctx, &doc.org, doc.date)?;
        let org_vat_payer = ctx.is_vat_payer(&doc.org, doc.date)?;
        let rates = crate::accounting::vat::VatRates::on(ctx, doc.date)?;
        // «Залишки по рахунках» and the tabs of the modules (`opening_contributor`)
        for r in account_rows(ctx, doc)? {
            let row = &r.row;
            let line =
                AccountLine::read_draft_in(row, &crate::typed::Currencies::of(ctx)).strict()?;
            if line.is_zero() {
                continue;
            }
            let account = line.account_code();
            let s = line.subs();
            let (dr, cr) = (
                // saturate: a blank row debit counts as zero (a row has either the debit or the
                // credit)
                line.dr.unwrap_or(Amount::ZERO),
                // saturate: a blank row credit counts as zero (a row has either the debit or the
                // credit)
                line.cr.unwrap_or(Amount::ZERO),
            );
            let (qty, cur) = (line.qty, line.cur_amount);
            let currency = match line.currency {
                Some(c) => Some(currency_of_code(
                    &ctx.catalog_item_of(Currency::CODE, &c.id())?.code,
                )?),
                None => None,
            };
            // An off-balance account (class 0) does not correspond with the balance-sheet
            // account 00: its balance is a single-sided entry (Інструкція № 291, клас 0).
            let corr = if ctx.account(account)?.is_some_and(|a| a.off_balance) {
                ""
            } else {
                OPENING_ACCOUNT
            };
            // The row on an account kept in a shared register moves it by its subconto.
            let side = Side {
                account,
                subs: &s,
                row: Some(row),
                net: dr - cr,
                qty,
                cur: crate::platform::integrity::SideCur::of(cur),
            };
            // The money entered at the start is no movement of the period (nature «Вступний
            // залишок», the other side is 00).
            for m in register_movement(
                ctx,
                &registers,
                side,
                crate::register_side::OtherSide::account(OPENING_ACCOUNT),
                doc.id,
            )? {
                set.movement(m);
            }
            // The balance in the row currency, when the row has both.
            let in_currency = cur.filter(|_| currency.is_some());
            // The block of the row goes to the side of the account (00 takes nothing); its path
            // names the field of a required type left empty.
            let block = format!(
                "{}[{}].{}",
                r.table,
                r.index,
                AccountLine::F.analytics.name()
            );
            if !dr.is_zero() {
                let mut e = GlEntry::between(
                    crate::typed::Account::stored(account),
                    crate::typed::Account::stored(corr),
                    dr,
                )
                // saturate: a blank subconto is an empty value in the entry
                .dr_subs(s.iter().map(|v| v.clone().unwrap_or_default()));
                if let Some(a) = &line.analytics {
                    e = e.dr_analytics(&chart, a);
                }
                e.hints.dr_block = Some(block.clone());
                if let Some(q) = qty {
                    e = e.dr_qty(q);
                }
                if let Some(c) = in_currency {
                    e = e.dr_cur(c);
                }
                set.entry(e.content("Введення залишків"));
            }
            if !cr.is_zero() {
                let mut e = GlEntry::between(
                    crate::typed::Account::stored(corr),
                    crate::typed::Account::stored(account),
                    cr,
                )
                // saturate: a blank subconto is an empty value in the entry
                .cr_subs(s.iter().map(|v| v.clone().unwrap_or_default()));
                if let Some(a) = &line.analytics {
                    e = e.cr_analytics(&chart, a);
                }
                e.hints.cr_block = Some(block.clone());
                if let Some(q) = qty {
                    e = e.cr_qty(q);
                }
                if let Some(c) = in_currency {
                    e = e.cr_cur(c);
                }
                set.entry(e.content("Введення залишків"));
            }
        }
        let t = tables(ctx, doc)?;
        let stock = StockLine::F;
        let mut stock_accounts: Option<crate::stock::StockAccounts> = None;
        // A row with a balance of zero posts nothing.
        for line in t.stock.iter().filter(|l| !l.is_zero()) {
            let warehouse = line
                .warehouse
                .ok_or_else(|| required(stock.warehouse.name(), stock.warehouse.label()))?
                .id();
            let item = line
                .item
                .ok_or_else(|| required(stock.item.name(), stock.item.label()))?
                .id();
            // saturate: a blank row quantity counts as zero (the row check rejects it)
            let qty = line.qty.unwrap_or(Qty::ZERO);
            // saturate: a blank row amount counts as zero (the row check rejects it)
            let amount = line.amount.unwrap_or(Amount::ZERO);
            // A row without an account gets the stock account of the item by the rule of the core
            // (its kind, its own `stockAccount`; Інструкція № 291: 201, 22, 25, 26, 281…), not a
            // «typical» 281 that bypasses the rule.
            let account = match &line.account {
                Some(a) => a.code().to_string(),
                None => {
                    let rule = match &stock_accounts {
                        Some(r) => r,
                        None => stock_accounts.insert(crate::stock::StockAccounts::new(
                            crate::accounting::policy::PolicyReadExt::policy(
                                ctx, &doc.org, doc.date,
                            )?,
                        )),
                    };
                    rule.of(ctx, &item)?.to_string()
                }
            };
            let account = account.as_str();
            set.movement(
                RegMovement::receipt("stock")
                    .dim("warehouse", warehouse)
                    .dim("item", item)
                    .dim("batch", doc.id)
                    .qty("qty", qty)
                    .amount("amount", amount),
            );
            set.entry(
                GlEntry::between(
                    crate::typed::Account::stored(account),
                    crate::acc::OPENING_BALANCES.account(),
                    amount,
                )
                .dr_subs([item.to_string(), warehouse.to_string()])
                .dr_qty(qty)
                .content("Введення залишків товарів"),
            );
        }
        for line in t.settlements.iter().filter(|l| !l.is_zero()) {
            let f = SettlementLine::F;
            let cp = line
                .counterparty
                .ok_or_else(|| {
                    Error::field(
                        f.counterparty.name(),
                        format!("Не заповнено поле «{}»", f.counterparty.label()),
                    )
                })?
                .id();
            let contract = line.contract_id();
            let side = line.side;
            // saturate: a blank row amount counts as zero (the row check rejects it)
            let amount = line.amount.unwrap_or(Amount::ZERO);
            // saturate: a blank row VAT counts as zero: a balance without VAT
            let vat = line.vat_amount.unwrap_or(Amount::ZERO);
            // The currency of the settlement is the currency of its contract (the register reads
            // `curAmount` in it, `settlements::register`). A hryvnia row keeps `curAmount` =
            // amount, a currency row the amount typed, never the hryvnias (otherwise 41 000,00 грн
            // would be read as 41 000,00 USD); `validate` rejects a currency row without it
            // (НП(С)БО 21 п. 7 «а», 8).
            let code = line.currency_code(ctx)?;
            let foreign = code != crate::info::UAH;
            let cur = if foreign {
                CurAmount::new(
                    // saturate: a blank row currency amount counts as zero (the row check names a
                    // currency without one)
                    line.cur_amount.map_or(Amount::ZERO, CurAmount::amount),
                    currency_of_code(&code)?,
                )
            } else {
                CurAmount::uah(amount)
            };
            let sign = if amount.is_negative() { -1 } else { 1 };
            set.movement(
                RegMovement::new("settlements", sign)
                    .dim("counterparty", cp)
                    .dim_opt("contract", contract)
                    .dim("side", side_code(side))
                    .amount("amount", amount.abs())
                    .amount("curAmount", cur.amount().abs())
                    .amount("vatAmount", vat.abs()),
            );
            let subs = [
                cp.to_string(),
                // saturate: a row without a contract has a blank contract subconto
                contract.map(|c| c.to_string()).unwrap_or_default(),
            ];
            // The sub-account follows the counterparty, not the currency (Інструкція № 291,
            // рах. 36, 63): a nonresident goes to 362 / 632, a domestic party to 361 / 631 with the
            // amount in the currency of its contract.
            let party = crate::accounting::settlements::accounts::foreign_accounts(ctx, &cp)?;
            let advance = amount.is_negative();
            let default_account = match (side, advance, party) {
                (Some(OpeningSide::Customer), false, false) => acc::DOMESTIC_CUSTOMERS.code(),
                (Some(OpeningSide::Customer), false, true) => acc::FOREIGN_CUSTOMERS.code(),
                (Some(OpeningSide::Customer), true, _) => acc::ADVANCES_RECEIVED.code(),
                (Some(OpeningSide::Supplier), false, false) => acc::SUPPLIERS.code(),
                (Some(OpeningSide::Supplier), false, true) => acc::FOREIGN_SUPPLIERS.code(),
                (Some(OpeningSide::Supplier), true, _) | (None, _, _) => {
                    acc::ADVANCES_ISSUED.code()
                }
            };
            // saturate: a row without an account takes the account of its section
            let account = line.account.as_ref().map_or(default_account, Account::code);
            let debit_side = matches!(
                (side, advance),
                (Some(OpeningSide::Customer), false) | (Some(OpeningSide::Supplier), true)
            );
            let with_currency = foreign && ctx.account(account)?.is_some_and(|a| a.currency);
            let cur = cur.abs();
            let e = if debit_side {
                let mut e = GlEntry::between(
                    crate::typed::Account::stored(account),
                    crate::acc::OPENING_BALANCES.account(),
                    amount.abs(),
                )
                .dr_subs(subs.clone());
                if with_currency {
                    e = e.dr_cur(cur);
                }
                e
            } else {
                let mut e = GlEntry::between(
                    crate::acc::OPENING_BALANCES.account(),
                    crate::typed::Account::stored(account),
                    amount.abs(),
                )
                .cr_subs(subs.clone());
                if with_currency {
                    e = e.cr_cur(cur);
                }
                e
            };
            set.entry(e.content("Введення залишків розрахунків"));
            // A debt always comes from a shipment before the opening date, so the first event took
            // place whatever the VAT inside it (also an exempt supply, ст. 197 ПКУ), and its later
            // payment is not a first event (п. 187.1, 198.2 ПКУ). An advance was a first event too,
            // even without VAT (an exempt supply). Without VAT, contracts whose payments are never
            // a first event (export, «без ПДВ», a nonresident) need no record. The first-event
            // slice at the start of the books is a debt and an advance, with or without VAT; see
            // `engine::vat::payment`.
            if org_vat_payer
                && crate::vat::payment::opening_first_event(
                    ctx,
                    crate::typed::Ref::new(cp),
                    contract.map(crate::typed::Ref::new),
                    vat,
                    if amount.is_positive() {
                        crate::settlements::PositionPart::Debt
                    } else {
                        crate::settlements::PositionPart::Advance
                    },
                    match side {
                        Some(OpeningSide::Supplier) => crate::settlements::Side::Supplier,
                        Some(OpeningSide::Customer) | None => crate::settlements::Side::Customer,
                    },
                )?
            {
                set.movement(opening_vat_event(
                    &rates,
                    crate::typed::Ref::new(cp),
                    contract.map(crate::typed::Ref::new),
                    side,
                    (amount, vat),
                    line.advance_vat_rate,
                ));
            }
        }
        for line in t.cash.iter().filter(|l| !l.is_zero()) {
            let f = CashLine::F;
            let kind = line.kind.map(CashKind::holder);
            let holder = match kind {
                Some(HolderKind::Bank) => line
                    .bank_account
                    .ok_or_else(|| required(f.bank_account.name(), f.bank_account.label()))?
                    .id(),
                Some(HolderKind::Cash) | None => line
                    .cash_desk
                    .ok_or_else(|| required(f.cash_desk.name(), f.cash_desk.label()))?
                    .id(),
            };
            let code = crate::accounting::fx::currency_code(ctx, line.currency.map(|c| c.id()))?;
            // saturate: a blank row amount counts as zero (the row check rejects it)
            let amount = line.amount.unwrap_or(Amount::ZERO);
            let foreign = code != crate::info::UAH;
            let cur = if foreign {
                CurAmount::new(
                    // saturate: a blank row currency amount counts as zero (the row check names a
                    // currency without one)
                    line.cur_amount.map_or(Amount::ZERO, CurAmount::amount),
                    currency_of_code(&code)?,
                )
            } else {
                CurAmount::uah(amount)
            };
            // The account of the holder follows from its kind (the СЕА account is 315, a deposit
            // 313 / 314, `cash::default_bank_gl`) unless the card or the row names another.
            let default_account = match kind {
                Some(HolderKind::Bank) => {
                    let card = ctx.catalog_item_of(BankAccount::CODE, &holder)?;
                    let bf = crate::accounting::cash::BankAccountData::F;
                    let kind = card.data.read_code(bf.kind)?;
                    card.data
                        .read(bf.account)?
                        .map(|a| a.code().to_string())
                        .map_or_else(
                            || crate::accounting::cash::default_bank_gl(&kind, foreign).to_string(),
                            |a| a.trim().to_string(),
                        )
                }
                Some(HolderKind::Cash) | None if foreign => acc::CASH_FOREIGN.code().to_string(),
                Some(HolderKind::Cash) | None => acc::CASH_UAH.code().to_string(),
            };
            let account = line
                .account
                .as_ref()
                // saturate: a row without an account takes the account of its section
                .map_or(default_account, |a| a.code().to_string());
            // Money entered at the start is not a movement of the period (nature «Вступний
            // залишок»: the constructor of a money movement takes its nature).
            set.regs.extend(
                crate::accounting::cash::CashMove::of_code(
                    // saturate: a row without a kind of holder is a cash desk (the default of the
                    // column)
                    kind.unwrap_or(HolderKind::Cash),
                    Some(crate::accounting::cash::HolderRef::new(holder)),
                    &code,
                    crate::accounting::cash::MoneyNature::Opening,
                )?
                .valued(kernel::Valued::new(cur, amount).ok_or_else(|| {
                    Error::internal("вступний залишок у гривнях: дві різні суми")
                })?)?
                .movements(),
            );
            let mut e = GlEntry::between(
                crate::typed::Account::stored(&account),
                crate::acc::OPENING_BALANCES.account(),
                amount,
            )
            .dr_subs([holder.to_string()]);
            if foreign && ctx.account(&account)?.is_some_and(|a| a.currency) {
                e = e.dr_cur(cur);
            }
            set.entry(e.content("Введення залишків грошових коштів"));
        }
        Ok(set)
    }
}

/// The rows of «Товари» whose account is not the stock account of their item by the rule of the
/// core (`stock::item_accounts`: the kind of the card or its own account). This is a warning, not
/// an error: the accountant may knowingly keep a balance on another account.
fn stock_account_problems(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &Document,
) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    let mut rule: Option<crate::stock::StockAccounts> = None;
    let line = StockLine::F;
    for (i, row) in doc.rows(STOCK.name()).iter().enumerate() {
        // Row validation reports a malformed value.
        let (Ok(Some(account)), Ok(Some(item))) = (row.read(line.account), row.read(line.item))
        else {
            continue;
        };
        let rule = match &rule {
            Some(r) => r,
            None => rule.insert(crate::stock::StockAccounts::new(
                crate::accounting::policy::PolicyReadExt::policy(ctx, &doc.org, doc.date)?,
            )),
        };
        let expected = rule.of(ctx, &item.id())?;
        if expected.code() != account.code() {
            // Row validation reports a missing card.
            let Some(card) = ctx.catalog_item_opt(&item.id())? else {
                continue;
            };
            let name = card.name;
            out.push(Notice::on(
                EngineRecordNotice::OpeningStockAccountDiffers,
                FieldError::new(
                    format!("{}[{i}].{}", STOCK.name(), line.account.name()),
                    format!(
                        "Товари, рядок {}: рахунок {}, а за карткою «{name}» (вид або рахунок обліку) — {}",
                        i + 1,
                        account.code(),
                        expected.code()
                    ),
                ),
            ));
        }
    }
    Ok(out)
}

/// «Не заповнено поле «…»» of a field of a row (the text of `Fields::req_id`).
fn required(field: &str, label: &str) -> Error {
    Error::field(field, format!("Не заповнено поле «{label}»"))
}

impl OpeningBalanceType {
    /// Problems with rows of «Залишки по рахунках» on accounts that a shared register keeps
    /// ([`side_problems`]).
    fn account_row_problems(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        doc: &Document,
    ) -> Result<Vec<RowProblem>> {
        let accounts = RegisterAccounts::load(ctx, &doc.org, doc.date)?;
        let mut out = Vec::new();
        for r in account_rows(ctx, doc)? {
            let (row, i) = (&r.row, r.index);
            // saturate(input): `account_row_problems` reads the input of a form, a card or a draft
            // before it is saved; the generic save check names a malformed field
            let line = AccountLine::read_draft_in(row, &crate::typed::Currencies::of(ctx)).value;
            // A row without a balance posts nothing, so its analytics are not asked for.
            if line.is_zero() {
                continue;
            }
            let subs = line.subs();
            // saturate: a blank row debit or credit counts as zero (a row has one of them)
            let net = line.dr.unwrap_or(Amount::ZERO) - line.cr.unwrap_or(Amount::ZERO);
            let side = Side {
                account: line.account_code(),
                subs: &subs,
                row: Some(row),
                net,
                qty: line.qty,
                cur: crate::platform::integrity::SideCur::of(line.cur_amount),
            };
            let fields = SideFields {
                account: AccountLine::F.account.name(),
                prefix: SUB_PREFIX,
                label: "",
            };
            for p in side_problems(
                ctx,
                &accounts,
                Place::Opening,
                fields,
                side,
                line.currency.map(|c| c.id()),
                Some(OPENING_ACCOUNT),
            )? {
                let at = path(&r.table, i, &r.field(ctx, &p.field));
                out.push(RowProblem::at(p, at, |m| row_msg(&r.label, i, m)));
            }
        }
        Ok(out)
    }
}

/// Structural invariants of «Введення залишків» (the pipeline runs them on posting with the generic
/// checks): at least one row; the rows of «Залишки по рахунках» and of the module tabs (a leaf
/// account, not 00, one side, not negative, an off-balance account by debit, the register sides),
/// of the stock, the settlements and the money.
impl DocInvariants for OpeningBalance {
    type Reading = DocDraft<OpeningBalance>;

    fn check_reads(
        draft: &Self::Reading,
        r: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        // A malformed value of a row stops the checks with its error alone (`strict()?`): the
        // messages found before it are dropped, as they were.
        let mut own = Vec::new();
        check_rows(r, &draft.doc, &mut own)?;
        errors.extend(own);
        Ok(())
    }
}

/// Checks the invariants of [`OpeningBalance`].
fn check_rows(ctx: &dyn PostingReads, doc: &Document, errors: &mut Vec<FieldError>) -> Result<()> {
    // The balances are as of the eve of the first accounting day. That day must not be earlier than
    // the program's limit for the tax system of the organization on that day (01.01.2011; the
    // single tax: 01.01.2012).
    let first_day = kernel::dates::next_day(doc.date);
    if ctx.catalog_item_opt(&doc.org)?.is_some() {
        use crate::accounting::tax_profile::TaxProfileReadExt;
        let system = ctx.tax_profile(&doc.org, first_day)?.tax_system;
        let floors = crate::accounting::tax_profile::AccountingFloors::load(ctx)?;
        if first_day < floors.of(system) {
            errors.push(FieldError::new("date", floors.refusal(system)));
        }
    }
    let chart: Chart = ctx.chart()?;
    let mut names = Vec::new();
    OpeningBalanceTables::names(&mut names);
    let total_rows: usize =
        names.iter().map(|t| doc.rows(t).len()).sum::<usize>() + contributed_rows(ctx.app(), doc);
    if total_rows == 0 {
        errors.push(FieldError::new(
            "",
            "Документ не містить жодного рядка залишків",
        ));
    }
    let mut all_zero = true;
    for r in account_rows(ctx, doc)? {
        let (row, i, label) = (&r.row, r.index, r.label.as_str());
        let at = |field: &str| path(&r.table, i, &r.field(ctx, field));
        let line = AccountLine::read_draft_in(row, &crate::typed::Currencies::of(ctx)).strict()?;
        all_zero = all_zero && line.is_zero();
        let f = AccountLine::F;
        let account = line.account_code();
        // saturate: a blank row debit counts as zero (a row has either the debit or the credit)
        let dr = line.dr.unwrap_or(Amount::ZERO);
        // saturate: a blank row credit counts as zero (a row has either the debit or the credit)
        let cr = line.cr.unwrap_or(Amount::ZERO);
        if account == OPENING_ACCOUNT {
            errors.push(FieldError::new(
                at(f.account.name()),
                row_msg(label, i, "рахунок 00 є допоміжним"),
            ));
        } else if !chart.is_leaf(account) {
            errors.push(FieldError::new(
                at(f.account.name()),
                row_msg(
                    label,
                    i,
                    &format!("рахунок {account} має субрахунки, вкажіть субрахунок"),
                ),
            ));
        }
        if line.dr.is_none() && line.cr.is_none() {
            errors.push(FieldError::new(
                at(f.dr.name()),
                row_msg(label, i, BLANK_BALANCE),
            ));
        } else if line.is_zero() {
            // No balance: the row posts nothing.
        } else if dr.is_zero() == cr.is_zero() {
            errors.push(FieldError::new(
                at(f.dr.name()),
                row_msg(label, i, "вкажіть суму або в Дт, або в Кт"),
            ));
        } else if !cr.is_zero() && chart.get(account).is_some_and(|a| a.off_balance) {
            // Off-balance accounts are kept by debit only (Інструкція № 291, клас 0).
            errors.push(FieldError::new(
                at(f.cr.name()),
                row_msg(
                    label,
                    i,
                    &format!("залишок позабалансового рахунку {account} вводиться за дебетом"),
                ),
            ));
        }
        for (side, value) in [(f.dr, dr), (f.cr, cr)] {
            if value.is_negative() {
                errors.push(FieldError::new(
                    at(side.name()),
                    row_msg(label, i, "сума не може бути від'ємною"),
                ));
            }
        }
    }
    let t = tables(ctx, doc)?;
    // A document whose every balance is zero posts nothing: it is not needed.
    let all_zero = all_zero
        && t.stock.iter().all(StockLineDraft::is_zero)
        && t.settlements.iter().all(SettlementLineDraft::is_zero)
        && t.cash.iter().all(CashLineDraft::is_zero);
    if all_zero && errors.is_empty() {
        errors.push(FieldError::new(
            "",
            "Усі залишки нульові: проводити нічого, документ не потрібен",
        ));
    }
    let (sf, stock_label) = (StockLine::F, STOCK.label());
    for (i, line) in t.stock.iter().enumerate() {
        let at = |field: &str| path(STOCK.name(), i, field);
        // saturate: a blank quantity is not positive, so it is rejected here
        if !line.is_zero() && !line.qty.unwrap_or(Qty::ZERO).is_positive() {
            errors.push(FieldError::new(
                at(sf.qty.name()),
                row_msg(stock_label, i, "кількість має бути більшою за нуль"),
            ));
        }
        // saturate: a blank amount is not negative; its own check judges the amount
        if line.amount.unwrap_or(Amount::ZERO).is_negative() {
            errors.push(FieldError::new(
                at(sf.amount.name()),
                row_msg(stock_label, i, "сума не може бути від'ємною"),
            ));
        }
        if let Some(a) = &line.account
            && chart
                .get(a.code())
                .is_none_or(|acc| !acc.quantitative || !chart.is_leaf(a.code()))
        {
            errors.push(FieldError::new(
                at(sf.account.name()),
                row_msg(
                    stock_label,
                    i,
                    "рахунок має бути кількісним субрахунком обліку запасів",
                ),
            ));
        }
    }
    let (f, settlements_label) = (SettlementLine::F, SETTLEMENTS.label());
    for (i, line) in t.settlements.iter().enumerate() {
        let at = |field: &str| path(SETTLEMENTS.name(), i, field);
        // saturate: a blank row amount counts as zero (rejected below)
        let amount = line.amount.unwrap_or(Amount::ZERO);
        if amount.is_zero() && !line.is_zero() {
            errors.push(FieldError::new(
                at(f.amount.name()),
                row_msg(settlements_label, i, "сума не може бути нульовою"),
            ));
        }
        // The VAT inside a debt or an advance is a part of it (ПКУ п. 193.1; the same rule as the
        // wizard «Нове підприємство» and `engine.settlements_vat_within_amount`).
        // saturate: a blank row VAT counts as zero: a balance without VAT
        if line.vat_amount.unwrap_or(Amount::ZERO).abs() > amount.abs() {
            errors.push(FieldError::new(
                at(f.vat_amount.name()),
                row_msg(
                    settlements_label,
                    i,
                    "ПДВ не може перевищувати суму боргу чи авансу",
                ),
            ));
        }
        if let (Some(contract), Some(cp)) = (line.contract, line.counterparty) {
            let c = ctx.catalog_item_of(Contract::CODE, &contract.id())?;
            if c.data.read(ContractData::F.counterparty)?.map(|r| r.id()) != Some(cp.id()) {
                errors.push(FieldError::new(
                    at(f.contract.name()),
                    row_msg(
                        settlements_label,
                        i,
                        "договір укладено з іншим контрагентом",
                    ),
                ));
            }
        }
        // The details of a tax invoice on an advance belong to a buyer's advance only; with a rate
        // without VAT, there is no VAT inside the advance (ст. 195, 197 ПКУ).
        let invoice_given = line.advance_vat_rate.is_some()
            || line.advance_invoice_number.is_some()
            || line.advance_invoice_date.is_some()
            || line.advance_invoice_line.is_some()
            || line.advance_invoice_description.is_some()
            || line.advance_invoice_uktzed.is_some()
            || line.advance_invoice_unit.is_some()
            || line.advance_invoice_qty.is_some()
            || line.advance_invoice_price.is_some();
        if line.advance_invoice_line.is_some_and(|n| n < 1) {
            errors.push(FieldError::new(
                at(f.advance_invoice_line.name()),
                row_msg(settlements_label, i, "номер рядка ПН — від 1"),
            ));
        }
        if invoice_given && !(amount.is_negative() && line.side == Some(OpeningSide::Customer)) {
            errors.push(FieldError::new(
                at(f.advance_vat_rate.name()),
                row_msg(
                    settlements_label,
                    i,
                    "ставку, номер і дату ПН на аванс вказують лише для авансу покупця (від'ємна сума, сторона «Покупець»)",
                ),
            ));
        }
        if let Some(rate) = line.advance_vat_rate
            && !rate.is_taxed()
            && line.vat_amount.is_some_and(|v| !v.is_zero())
        {
            errors.push(FieldError::new(
                at(f.vat_amount.name()),
                row_msg(
                    settlements_label,
                    i,
                    &format!(
                        "аванс за ставкою «{}» ПДВ не містить — ПДВ має бути 0",
                        rate.label()
                    ),
                ),
            ));
        }
        for (field, text) in line.currency_problems(ctx)? {
            errors.push(FieldError::new(
                at(field),
                row_msg(settlements_label, i, &text),
            ));
        }
    }
    let (cf, cash_label) = (CashLine::F, CASH.label());
    for (i, line) in t.cash.iter().enumerate() {
        let at = |field: &str| path(CASH.name(), i, field);
        match line.kind {
            Some(CashKind::Bank) if line.bank_account.is_none() => {
                errors.push(FieldError::new(
                    at(cf.bank_account.name()),
                    row_msg(cash_label, i, "не вказано банківський рахунок"),
                ));
            }
            Some(CashKind::Cash) if line.cash_desk.is_none() => {
                errors.push(FieldError::new(
                    at(cf.cash_desk.name()),
                    row_msg(cash_label, i, "не вказано касу"),
                ));
            }
            Some(CashKind::Bank | CashKind::Cash) | None => {}
        }
        // saturate: a blank amount is not positive, so it is rejected here
        if !line.is_zero() && !line.amount.unwrap_or(Amount::ZERO).is_positive() {
            errors.push(FieldError::new(
                at(cf.amount.name()),
                row_msg(cash_label, i, "сума має бути більшою за нуль"),
            ));
        }
        let currency = crate::accounting::fx::currency_code(ctx, line.currency.map(|c| c.id()))?;
        // saturate: a blank currency amount is not positive, so it is rejected here
        if currency != crate::info::UAH
            && !line.is_zero()
            && !line.cur_amount.is_some_and(CurAmount::is_positive)
        {
            errors.push(FieldError::new(
                at(cf.cur_amount.name()),
                row_msg(cash_label, i, "вкажіть суму у валюті"),
            ));
        }
    }
    errors.extend(
        OpeningBalanceType
            .account_row_problems(ctx, doc)?
            .into_iter()
            .filter_map(RowProblem::into_refusal),
    );
    Ok(())
}

impl DocumentType for OpeningBalanceType {
    fn meta(&self) -> DocumentTypeMeta {
        let mut meta = DocumentTypeMeta::of(
            OpeningBalance::CODE,
            "Введення залишків",
            "Введення залишків",
        )
        .total_labels(&[
            ("dr", "Дебет"),
            ("cr", "Кредит"),
            ("difference", "Різниця Дт − Кт"),
        ])
        .total_labels(&[("total", "Оборот")])
        .moves(&["stock", "settlements", "cash", "vat_events"])
        .number_prefix("ВЗ-")
        .tables_of::<OpeningBalanceTables>();
        for table in &mut meta.tables {
            table.skips_blank_rows = true;
        }
        meta
    }

    /// A row left blank at the end of a table (the one Ins adds) is not stored
    /// ([`crate::meta::TableMeta::skips_blank_rows`]).
    fn fill_on_save(&self, _ctx: &dyn PostingReads, doc: &mut Document) -> Result<()> {
        for rows in doc.tables.values_mut() {
            while rows.last().is_some_and(blank_row) {
                rows.pop();
            }
        }
        Ok(())
    }

    fn fill(&self, ctx: &dyn InteractiveReads, doc: &mut Document) -> Result<()> {
        // A blank contract of a settlement row gets the «Основний договір» of the counterparty.
        let accounts = RegisterAccounts::load(ctx, &doc.org, doc.date)?;
        let org = doc.org;
        let subs: [FieldId<SubcontoValue, AccountLine>; 3] = [
            AccountLine::F.sub1,
            AccountLine::F.sub2,
            AccountLine::F.sub3,
        ];
        let chart = ctx.chart()?;
        for row in doc.rows_mut(ACCOUNTS.name()) {
            // saturate(input): a damaged account of the draft counts as blank here (the row check
            // rejects it)
            let code = row.read(AccountLine::F.account).ok().flatten();
            // saturate: a row without an account has a blank code (the row check rejects it)
            let code = code.as_ref().map_or("", Account::code).to_string();
            let mut values = row_subs(row, SUB_PREFIX)?;
            let contract = fill_contract(ctx, &org, &accounts, &code, &mut values)?;
            // A blank kind of 643 gets the typical one («ПДВ авансу»; for a contract with a
            // commission agent, «товари в комісіонера»), which the accountant may change.
            // saturate(input): row validation reports a damaged amount
            let cr: Option<Amount> = row.read(AccountLine::F.cr).ok().flatten();
            // A row with a credit amount is a credit balance.
            let debit = !cr.is_some_and(|a| !a.is_zero());
            let kind = crate::accounting::vat::balance_kind::fill_default(
                ctx,
                &chart,
                &code,
                debit,
                OPENING_ACCOUNT,
                &mut values,
            )?;
            if contract || kind {
                for (field, v) in subs.into_iter().zip(values) {
                    if let Some(v) = v {
                        row.write(field, super::subconto_value(v));
                    }
                }
            }
        }
        // A blank account of a «Товари» row gets the stock account of its item by the rule of the
        // core (not a «typical» 281).
        let mut stock_accounts: Option<crate::stock::StockAccounts> = None;
        let date = doc.date;
        for row in doc.rows_mut(STOCK.name()) {
            let line = StockLine::F;
            if !row.blank_at(line.account) {
                continue;
            }
            // saturate(input): row validation reports a damaged item
            let Ok(Some(item)) = row.read(line.item) else {
                continue;
            };
            let rule = match &stock_accounts {
                Some(r) => r,
                None => stock_accounts.insert(crate::stock::StockAccounts::new(
                    crate::accounting::policy::PolicyReadExt::policy(ctx, &org, date)?,
                )),
            };
            let account = rule.of(ctx, &item.id())?;
            row.write(line.account, account.account().clone());
        }
        // Totals are informative; incomplete rows are ignored here and reported by validation.
        let mut dr = Amount::ZERO;
        let mut cr = Amount::ZERO;
        if let Some(set) = crate::unless_refused(self.movements(ctx, doc))? {
            // Only the entries through 00: single-sided balances of off-balance accounts are
            // outside the balance of the opening.
            for e in &set.gl {
                if e.cr == OPENING_ACCOUNT {
                    dr += e.amount;
                } else if e.dr == OPENING_ACCOUNT {
                    cr += e.amount;
                }
            }
        }
        OpeningBalanceTotals {
            dr: Some(dr),
            cr: Some(cr),
            difference: Some(dr - cr),
            // The amount of the document in the journal is its turnover through 00, the larger side
            // (otherwise a document with the single entry Дт 00 Кт 401 would show 0,00, and the
            // accountant would take it for an empty one); when balanced, it equals both the debit
            // and the credit.
            total: Some(dr.max(cr)),
        }
        .write(&mut doc.totals);
        Ok(())
    }

    /// Warnings about rows of «Залишки по рахунках» (a currency money account without a currency
    /// amount); a draft also gets what posting rejects ([`Phase::Edit`]). The rules of posting are
    /// the invariants of the structure, so there is nothing to check on withdrawal.
    fn check(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        let draft = !doc.is_posted();
        for p in self.account_row_problems(ctx, doc)? {
            if draft || !p.refuses() {
                p.report(out);
            }
        }
        out.notices(stock_account_problems(ctx, doc)?);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        // The rows of a posted document have every required field (`read`).
        OpeningBalanceTables::read_in(
            &doc.tables,
            &crate::typed::Currencies::of(ctx).with_header(&doc.header),
        )?;
        self.movements(ctx, doc)
    }
}
