//! Cash flow statement (forms № 3 and № 3-н).
//!
//! **Direct method.** Every ledger entry of the year with exactly one side on a cash account (CASH
//! = the accounts of balance sheet line 1165: 30, 31, 333, 334, 335, 351) is a receipt (debit of
//! CASH) or a payment (credit of CASH); entries between two cash accounts are internal and left
//! out. The line comes from the cash flow item (subconto `cash_flow_item` on the cash side, its
//! `f3LineIn` / `f3LineOut`), except:
//! * the revaluation of foreign currency cash by the closing step `fx_revaluation` (or an entry
//!   whose item is of kind `fx`) → line 3410;
//! * an item of kind `internal` against a non-cash account → `cash_flow_internal_mismatch`;
//! * payments of an operating item under a contract of investing activity → 3260 / 3205 («Пункт 3 …
//!   обирається через договір»). A contract marked operating (or not marked) whose settlements
//!   correspond only with non-current assets (10–12, 14–16, 286, 712 «реалізація необоротних
//!   активів», 741) is investing in substance (НП(С)БО 1, розд. I: інвестиційна діяльність —
//!   придбання та реалізація необоротних активів; рядки 3205, 3260):
//!   `cash_flow_contract_investing`; a contract that mixes non-current assets with other supplies
//!   stays operating with `cash_flow_contract_mixed`;
//! * no item (imported statements, 33x, old entries) → the line is inferred from the corresponding
//!   account (`cash_flow_item_inferred`), otherwise 3095 / 3190 (`cash_flow_item_missing`).
//!
//! An overdraft (a credit balance of 31 by bank account) is not cash in line 1165: its increase is
//! shown as a borrowing (3305) and its decrease as a repayment (3350), so that line 3415 equals
//! line 1165 (the practice is unverified).
//!
//! **Indirect method.** Section I starts from the result before tax (Ф2 2290) and adjusts it for
//! the non-cash items and the changes of the working capital lines of the balance sheet, leaving
//! out the non-cash non-operating entries (corresponding accounts 10–19, 40–46, 50–55, 60, 61, 671,
//! 684, the sale of non-current assets 712 / 741, contracts of investing and financing activity).
//! Sections II and III are those of the direct method, which is always computed as a control (C2);
//! line 3415 must equal line 1165 of the balance sheet (наказ Мінфіну від 11.04.2013 № 476: ф. 3-н
//! р. 3415 = ф. 1 р. 1165), otherwise `cash_flow_balance_mismatch`.

use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use engine::closing::gl::acc;
use engine::core_catalogs::{
    CashFlowActivity, CashFlowItemData, CashFlowKind, ContractData, F3_MEMO_LINES,
};
use engine::kinds::{CashFlowItem, Contract};
use engine::prelude::*;
use engine::typed::Kind;
use engine::year_frame::is_opening_entry;
use engine::year_frame::{PreStartData, PreStartPart};

use crate::extensions::loan_use::ContractLoanUse;
use crate::model::PROFIT_TAX_ITEM;
use crate::model::edition::{Edition, Side};
use crate::model::policy::{InterestActivity, StatementsPolicy};
use crate::queries::compute::{StatementColumn, SubCodes, apply_formulas, balance_parts};
use engine::format::money;
use engine::notice::Notice;

use crate::rules::notices::StatementsNotice as N;
use engine::fx::REVALUATION as FX_REVALUATION;

/// Cash accounts (balance sheet line 1165: «Грошові кошти та еквіваленти»).
pub const CASH: &[&str] = &[
    engine::acc::CASH.code(),
    engine::acc::BANK_ACCOUNTS.code(),
    engine::acc::CASH_IN_TRANSIT_UAH.code(),
    engine::acc::CASH_IN_TRANSIT_FOREIGN.code(),
    engine::acc::ELECTRONIC_MONEY_UAH.code(),
    engine::acc::CASH_EQUIVALENTS.code(),
];

pub fn is_cash(account: &str) -> bool {
    CASH.iter().any(|p| account.starts_with(p))
}

/// Accounts of the exchange differences (П(С)БО 21): operating 714/945, non-operating 744/974.
const FX_ACCOUNTS: &[&str] = &[
    engine::acc::OPERATING_EXCHANGE_GAINS.code(),
    engine::acc::NON_OPERATING_EXCHANGE_GAINS.code(),
    engine::acc::OPERATING_EXCHANGE_LOSSES.code(),
    engine::acc::NON_OPERATING_EXCHANGE_LOSSES.code(),
];

/// Settlement accounts with the subconto `contract` (Наказ 291 у програмі: [counterparty,
/// contract]): the settlements of a contract are their entries.
const CONTRACT_ROOTS: &[&str] = &[
    engine::acc::CUSTOMERS.code(),
    engine::acc::OTHER_DEBTORS_GROUP.code(),
    engine::acc::SUPPLIERS_GROUP.code(),
    engine::acc::OTHER_SETTLEMENTS.code(),
];

/// Accounts that do not tell the nature of a contract: VAT (641 against 643 / 644 and the
/// settlement account), the opening balances.
const NATURE_NEUTRAL: &[&str] = &[
    engine::acc::OPENING_BALANCES.code(),
    engine::acc::TAXES.code(),
    engine::acc::TAX_LIABILITIES.code(),
    engine::acc::TAX_CREDIT.code(),
];

/// Non-current assets (НП(С)БО 1, розд. I «інвестиційна діяльність»): capital investments and
/// fixed assets (10–12, 15, 16), long-term financial investments (14), non-current assets held
/// for sale (286).
const NON_CURRENT: &[&str] = &[
    engine::acc::FIXED_ASSETS.code(),
    engine::acc::OTHER_TANGIBLE_ASSETS.code(),
    engine::acc::INTANGIBLE_ASSETS.code(),
    engine::acc::LONG_TERM_INVESTMENTS.code(),
    engine::acc::CAPITAL_INVESTMENTS.code(),
    engine::acc::LONG_TERM_BIOLOGICAL_ASSETS.code(),
    engine::acc::ASSETS_HELD_FOR_SALE.code(),
];

/// Income from the sale of non-current assets: 712 with the income item `asset_sale` (the same
/// filter as line 3520 of form 3-н) and 741 «Дохід від реалізації фінансових інвестицій».
fn is_asset_sale(
    ctx: &ReadCtx<'_>,
    chart: &Chart,
    codes: &mut SubCodes,
    account: &str,
    sub: &[Option<String>; 3],
) -> Result<bool> {
    Ok(
        account.starts_with(engine::acc::FINANCIAL_INVESTMENT_SALES_INCOME.code())
            || account.starts_with(engine::acc::OTHER_CURRENT_ASSET_SALES_INCOME.code())
                && codes
                    .of(ctx, chart, account, sub, "income_item")?
                    .as_deref()
                    == Some("asset_sale"),
    )
}

/// What the settlements of a contract were for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Nature {
    /// Nothing but non-current assets.
    NonCurrent,
    /// Non-current assets and other supplies.
    Mixed,
    /// No non-current assets.
    Other,
}

/// The table that infers the line from the corresponding account when the entry has no cash flow
/// item: `(prefix, receipt line, payment line)`; the longest prefix wins (column «Типова кор.
/// рахунку»).
const INFER: &[(&str, &str, &str)] = &[
    ("10", "3205", "3260"),
    ("11", "3205", "3260"),
    ("12", "3205", "3260"),
    ("14", "3200", "3255"),
    ("15", "3205", "3260"),
    ("16", "3205", "3260"),
    ("183", "3230", "3275"),
    ("20", "3095", "3100"),
    ("21", "3095", "3100"),
    ("22", "3095", "3100"),
    ("23", "3095", "3100"),
    ("24", "3095", "3100"),
    ("25", "3095", "3100"),
    ("26", "3095", "3100"),
    ("27", "3095", "3100"),
    ("28", "3095", "3100"),
    ("286", "3205", "3190"),
    ("331", "3095", "3100"),
    ("332", "3095", "3100"),
    ("34", "3000", "3190"),
    ("35", "3200", "3255"),
    ("36", "3000", "3140"),
    ("37", "3095", "3190"),
    ("371", "3020", "3135"),
    ("372", "3095", "3190"),
    ("373", "3215", "3190"),
    ("374", "3035", "3190"),
    ("39", "3095", "3100"),
    ("40", "3300", "3345"),
    ("42", "3300", "3390"),
    ("45", "3340", "3345"),
    ("46", "3300", "3390"),
    ("48", "3010", "3190"),
    ("50", "3305", "3350"),
    ("52", "3305", "3350"),
    ("53", "3340", "3365"),
    ("55", "3305", "3350"),
    ("60", "3305", "3350"),
    ("61", "3305", "3350"),
    ("63", "3020", "3100"),
    (engine::acc::TAXES.code(), "3005", "3115"),
    ("642", "3005", "3115"),
    ("65", "3095", "3110"),
    ("66", "3095", "3105"),
    ("671", "3095", "3355"),
    ("672", "3095", "3345"),
    ("68", "3095", "3190"),
    ("681", "3015", "3140"),
    ("684", "3095", "3360"),
    ("685", "3305", "3100"),
    ("70", "3000", "3190"),
    ("71", "3095", "3190"),
    ("712", "3205", "3190"),
    ("713", "3040", "3190"),
    ("715", "3035", "3190"),
    ("72", "3220", "3190"),
    ("73", "3215", "3190"),
    ("731", "3220", "3190"),
    ("732", "3025", "3190"),
    ("74", "3095", "3190"),
    ("741", "3200", "3190"),
    ("76", "3095", "3190"),
    ("9", "3095", "3190"),
    // Overhead costs (91) paid to suppliers are treated like administrative and selling expenses
    // (supplier_payments: Дт 63, 685, 20–28, 39, 9x; other: 94, 97).
    ("91", "3095", "3100"),
    ("92", "3095", "3100"),
    ("93", "3095", "3100"),
];

fn infer(corr: &str, receipt: bool) -> Option<&'static str> {
    INFER
        .iter()
        .filter(|(p, _, _)| corr.starts_with(p))
        .max_by_key(|(p, _, _)| p.len())
        .map(|(_, i, o)| if receipt { *i } else { *o })
}

/// A cash flow item of the catalog.
#[derive(Debug, Clone, Default)]
struct Item {
    code: String,
    name: String,
    kind: Option<CashFlowKind>,
    activity: Option<CashFlowActivity>,
    line_in: String,
    line_out: String,
    memo: String,
}

/// A contract behind the settlements and how the statement classified it.
#[derive(Debug, Clone)]
struct ContractInfo {
    name: String,
    /// `activity` of the card, empty when not set.
    declared: Option<CashFlowActivity>,
    nature: Nature,
}

struct Cache {
    org: Id,
    /// The end of the period: the settlements of a contract are taken up to it.
    to: NaiveDate,
    items: HashMap<String, Option<Item>>,
    contracts: BTreeMap<String, Option<ContractInfo>>,
    /// The use of the borrowed money of each contract, by the id of the contract.
    loan_uses: BTreeMap<String, InterestActivity>,
    codes: SubCodes,
}

impl Cache {
    /// The cash flow item of the subconto value `id` (`None` if the value names no item card); a
    /// value that is not an id, or a failed read, is an error.
    fn item(&mut self, ctx: &ReadCtx<'_>, id: &str) -> Result<Option<Item>> {
        if let Some(i) = self.items.get(id) {
            return Ok(i.clone());
        }
        let item = match ctx
            .catalog_item_opt(&Id::parse(id)?)?
            .filter(|c| c.catalog_type == CashFlowItem::CODE)
        {
            None => None,
            Some(c) => {
                let d = c.data_draft::<CashFlowItemData>().strict()?;
                Some(Item {
                    code: c.code.clone(),
                    name: c.name.clone(),
                    kind: d.kind,
                    activity: d.activity,
                    // saturate: for an item without its line of form 3, the line is inferred from
                    // the corresponding account (`l.is_empty()` in `direct`)
                    line_in: d.f3_line_in.unwrap_or_default(),
                    // saturate: the same for the payments
                    line_out: d.f3_line_out.unwrap_or_default(),
                    // saturate: an item that is not of a memo line of form 3
                    memo: d.memo.unwrap_or_default(),
                })
            }
        };
        self.items.insert(id.to_string(), item.clone());
        Ok(item)
    }

    fn new(org: &Id, to: NaiveDate) -> Cache {
        Cache {
            org: *org,
            to,
            items: HashMap::new(),
            contracts: BTreeMap::new(),
            loan_uses: BTreeMap::new(),
            codes: SubCodes::default(),
        }
    }

    /// The contract in the subconto of `account` with the nature of its settlements.
    fn contract(
        &mut self,
        ctx: &ReadCtx<'_>,
        chart: &Chart,
        account: &str,
        sub: &[Option<String>; 3],
    ) -> Result<Option<(String, ContractInfo)>> {
        let Some(index) = chart
            .get(account)
            .and_then(|a| a.subconto_index("contract"))
        else {
            return Ok(None);
        };
        let Some(id) = sub.get(index).cloned().flatten() else {
            return Ok(None);
        };
        if let Some(c) = self.contracts.get(&id) {
            return Ok(c.clone().map(|c| (id, c)));
        }
        let card = ctx
            .catalog_item_opt(&Id::parse(&id)?)?
            .filter(|c| c.catalog_type == Contract::CODE);
        let info = match card {
            Some(card) => {
                let declared = card.data_draft::<ContractData>().strict()?.activity;
                let nature = if matches!(
                    declared,
                    Some(CashFlowActivity::Investing | CashFlowActivity::Financing)
                ) {
                    Nature::Other
                } else {
                    self.nature(ctx, chart, &id, index)?
                };
                Some(ContractInfo {
                    name: card.name.clone(),
                    declared,
                    nature,
                })
            }
            None => None,
        };
        self.contracts.insert(id.clone(), info.clone());
        Ok(info.map(|c| (id, c)))
    }

    /// The activity of the interest paid on `account` (684) with the subconto `sub`: the use of the
    /// borrowed money on the card of its contract (МР № 433 п. 4.7.11, 4.33), operating if there is
    /// no contract or value.
    fn interest_activity(
        &mut self,
        ctx: &ReadCtx<'_>,
        chart: &Chart,
        account: &str,
        sub: &[Option<String>; 3],
    ) -> Result<InterestActivity> {
        let Some(id) = chart
            .get(account)
            .and_then(|a| a.subconto_index("contract"))
            .and_then(|i| sub.get(i).cloned().flatten())
        else {
            return Ok(InterestActivity::default());
        };
        if let Some(a) = self.loan_uses.get(&id) {
            return Ok(*a);
        }
        let card = match Id::parse(&id) {
            Ok(i) => ctx.catalog_item_opt(&i)?,
            // saturate: a subconto that is not an id names no card
            Err(_) => None,
        };
        let activity = match card {
            Some(c) if c.catalog_type == Contract::CODE => ContractLoanUse::of(&c)?,
            Some(_) | None => InterestActivity::default(),
        };
        self.loan_uses.insert(id, activity);
        Ok(activity)
    }

    /// What the settlements of the contract `id` (subconto position `index` of the settlement
    /// accounts) up to the end of the period correspond with (the cash and the VAT left aside).
    fn nature(
        &mut self,
        ctx: &ReadCtx<'_>,
        chart: &Chart,
        id: &str,
        index: usize,
    ) -> Result<Nature> {
        let (mut non_current, mut other) = (false, false);
        for root in CONTRACT_ROOTS {
            if ctx.account(root)?.is_none() {
                continue;
            }
            let mut sub_filter: [Option<String>; 3] = Default::default();
            sub_filter[index] = Some(id.to_string());
            let entries = ctx.gl_entries(&EntryQuery {
                org: Some(self.org),
                to: Some(self.to),
                account: Some((*root).to_string()),
                sub_filter,
                ..Default::default()
            })?;
            for e in entries {
                let g = &e.entry;
                for (own, own_sub, corr, corr_sub) in [
                    (&g.dr, &g.dr_sub, &g.cr, &g.cr_sub),
                    (&g.cr, &g.cr_sub, &g.dr, &g.dr_sub),
                ] {
                    let ours = own.starts_with(root)
                        && own_sub.get(index).cloned().flatten().as_deref() == Some(id);
                    if !ours
                        || is_cash(corr)
                        || CONTRACT_ROOTS.iter().any(|p| corr.starts_with(p))
                        || NATURE_NEUTRAL.iter().any(|p| corr.starts_with(p))
                    {
                        continue;
                    }
                    if NON_CURRENT.iter().any(|p| corr.starts_with(p))
                        || is_asset_sale(ctx, chart, &mut self.codes, corr, corr_sub)?
                    {
                        non_current = true;
                    } else {
                        other = true;
                    }
                }
            }
        }
        Ok(match (non_current, other) {
            (true, false) => Nature::NonCurrent,
            (true, true) => Nature::Mixed,
            _ => Nature::Other,
        })
    }

    /// The activity of the contract in the subconto of `account` for the cash flow statement: the
    /// activity on the card when it is investing or financing; otherwise investing for a contract
    /// of non-current assets only, and operating for any other.
    fn contract_activity(
        &mut self,
        ctx: &ReadCtx<'_>,
        chart: &Chart,
        account: &str,
        sub: &[Option<String>; 3],
    ) -> Result<CashFlowActivity> {
        Ok(match self.contract(ctx, chart, account, sub)? {
            Some((_, c)) => match (c.declared, c.nature) {
                (Some(a @ (CashFlowActivity::Investing | CashFlowActivity::Financing)), _) => a,
                (_, Nature::NonCurrent) => CashFlowActivity::Investing,
                (Some(CashFlowActivity::Operating) | None, Nature::Mixed | Nature::Other) => {
                    CashFlowActivity::Operating
                }
            },
            None => CashFlowActivity::Operating,
        })
    }

    /// Diagnostics of the contracts whose activity was derived from the substance of their
    /// settlements.
    fn contract_diagnostics(&self, out: &mut Vec<Diagnostic>) {
        for (id, c) in &self.contracts {
            let Some(c) = c else { continue };
            // saturate(own_value): the keys come from the cache of this call, and `contract` parsed
            // each one strictly (`Id::parse(&id)?`) before storing it
            let link = Id::parse(id).ok().map(|id| Link::Catalog {
                catalog_type: Contract::CODE.into(),
                id,
            });
            let d = match c.nature {
                Nature::NonCurrent => Notice::new(
                    N::CashFlowContractInvesting,
                    format!(
                        "Договір «{}»{}: розрахунки за ним стосуються лише необоротних активів, тому рух коштів за договором показано в інвестиційній діяльності (рядки 3205, 3260)",
                        c.name,
                        if c.declared == Some(CashFlowActivity::Operating) {
                            " позначено як операційний, але"
                        } else {
                            ""
                        }
                    ),
                )
                .cause("НП(С)БО 1, розд. I: придбання та реалізація необоротних активів — інвестиційна діяльність"),
                Nature::Mixed => Notice::new(
                    N::CashFlowContractMixed,
                    format!(
                        "Договір «{}»: розрахунки стосуються і необоротних активів, і інших поставок; рух коштів за договором віднесено до операційної діяльності",
                        c.name
                    ),
                )
                .cause("НП(С)БО 1, розд. I: придбання та реалізація необоротних активів — інвестиційна діяльність"),
                Nature::Other => continue,
            };
            out.push(
                match link {
                    Some(l) => d.link(l),
                    None => d,
                }
                .into(),
            );
        }
    }
}

/// A classified cash movement (for the diagnostics and the tests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flow {
    pub line: String,
    pub amount: Amount,
    pub corr: String,
    pub recorder: Id,
}

/// All entries of the organization for the period (one query for the whole statement).
pub fn period_entries(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<StoredGlEntry>> {
    ctx.gl_entries(&EntryQuery {
        org: Some(*org),
        from: Some(from),
        to: Some(to),
        ..Default::default()
    })
}

fn add_line(col: &mut StatementColumn, line: &str, corr: &str, amount: Amount) {
    col.add(line, corr, amount);
}

/// Puts the cash flows «до початку обліку» ([`PreStartData::cash_flows`]) on their lines of form
/// № 3: each side on the line of its item (from the item card, as for a movement in the program,
/// with no corresponding account to infer it from), an item of kind `FX` on line 3410, and the
/// item's «у тому числі» line together with its line. Returns the net cash flow (received less
/// paid, with 3410), which the beginning of the year (3405) does not include. The rows were checked
/// when the document was posted (the item has the line of each of its sides, and there is no
/// internal transfer).
fn pre_start_flows(
    ctx: &ReadCtx<'_>,
    cache: &mut Cache,
    pre: &PreStartData,
    from: NaiveDate,
    col: &mut StatementColumn,
) -> Result<Amount> {
    let mut net = Amount::ZERO;
    for f in &pre.cash_flows {
        let item = cache.item(ctx, &f.item.to_string())?.ok_or_else(|| {
            Error::business(format!(
                "Обороти до початку обліку: статтю руху грошових коштів {} не знайдено",
                f.item
            ))
        })?;
        match item.kind {
            Some(CashFlowKind::Internal) => continue,
            Some(CashFlowKind::Fx) => add_line(col, "3410", acc::OPENING, f.inflow - f.outflow),
            Some(CashFlowKind::Flow) | None => {
                for (amount, line, what) in [
                    (f.inflow, &item.line_in, "надходження"),
                    (f.outflow, &item.line_out, "витрачання"),
                ] {
                    if amount.is_zero() {
                        continue;
                    }
                    if line.is_empty() {
                        return Err(Error::business(format!(
                            "Обороти до початку обліку: у статті «{}» немає рядка форми № 3 для {}",
                            item.name, what
                        )));
                    }
                    add_line(col, line, acc::OPENING, amount);
                    if F3_MEMO_LINES
                        .iter()
                        .any(|(memo, base)| *memo == item.memo && base == line)
                    {
                        add_line(col, &item.memo, acc::OPENING, amount);
                    }
                }
            }
        }
        net += f.inflow - f.outflow;
    }
    if let Some(e) = pre
        .entries
        .iter()
        .find(|e| e.part == PreStartPart::CashFlows)
    {
        col.diagnostics.push(
            Notice::new(
                N::PreStartIncluded,
                format!(
                    "Включено рух коштів до початку обліку за {}–{} ({}): рядок 3405 — залишок коштів на {} (вступні залишки мінус цей рух)",
                    kernel::format_date_ua(from),
                    kernel::format_date_ua(e.to),
                    e.label,
                    kernel::format_date_ua(from),
                ),
            )
            .into(),
        );
    }
    Ok(net)
}

/// The net cash flow «до початку обліку» of `pre` (received less paid, including the effect of the
/// exchange rates; internal transfers are not a cash flow). The opening balances of the cash
/// include it, but the beginning of the year (3405) of form № 3 does not (this matters for control
/// X1 in a year whose «На початок» column of the balance sheet is the opening balances).
pub fn pre_start_net(
    ctx: &ReadCtx<'_>,
    org: &Id,
    to: NaiveDate,
    pre: &PreStartData,
) -> Result<Amount> {
    let mut cache = Cache::new(org, to);
    let mut net = Amount::ZERO;
    for f in &pre.cash_flows {
        let internal = cache
            .item(ctx, &f.item.to_string())?
            .is_some_and(|i| i.kind == Some(CashFlowKind::Internal));
        if !internal {
            net += f.inflow - f.outflow;
        }
    }
    Ok(net)
}

/// Builds form № 3 (direct method) for `from..=to`. `cash_begin` and `cash_end` are the exact
/// values of line 1165 of the balance sheet on the day before `from` and on `to`.
pub fn direct(
    ctx: &ReadCtx<'_>,
    org: &Id,
    entries: &[StoredGlEntry],
    period: (NaiveDate, NaiveDate),
    cash: (Amount, Amount),
    ed: &Edition,
    pre_start: Option<&PreStartData>,
) -> Result<StatementColumn> {
    let (from, to) = period;
    let (cash_begin, cash_end) = cash;
    let chart = ctx.chart()?;
    let mut cache = Cache::new(org, to);
    let mut col = StatementColumn::default();
    let mut inferred: BTreeMap<String, (Amount, usize, Id)> = BTreeMap::new();
    let mut missing: Vec<(Amount, Id, bool)> = Vec::new();
    let mut mismatch: Vec<(String, String, Amount, Id)> = Vec::new();
    let mut opening_cash = Amount::ZERO;
    for e in entries {
        let g = &e.entry;
        let (dr_cash, cr_cash) = (is_cash(&g.dr), is_cash(&g.cr));
        // Movements between cash accounts are internal.
        if dr_cash == cr_cash {
            continue;
        }
        // The opening balances entered in the period (Дт 30/31 Кт 00) are not movements: they are
        // the cash at the beginning of the history kept in the program (line 3405).
        if is_opening_entry(g) {
            opening_cash += if dr_cash { g.amount } else { -g.amount };
            continue;
        }
        let receipt = dr_cash;
        let (cash_acc, cash_sub, corr, corr_sub) = if receipt {
            (&g.dr, &g.dr_sub, &g.cr, &g.cr_sub)
        } else {
            (&g.cr, &g.cr_sub, &g.dr, &g.dr_sub)
        };
        let item = match chart
            .get(cash_acc)
            .and_then(|a| a.subconto_index("cash_flow_item"))
            .and_then(|i| cash_sub.get(i).cloned().flatten())
        {
            Some(id) => cache.item(ctx, &id)?,
            None => None,
        };
        // 1. revaluation of currency cash → 3410 (receipt +, payment −)
        let is_fx = e.source == FX_REVALUATION
            || item
                .as_ref()
                .is_some_and(|i| i.kind == Some(CashFlowKind::Fx))
                && FX_ACCOUNTS.iter().any(|p| corr.starts_with(p));
        if is_fx {
            let v = if receipt { g.amount } else { -g.amount };
            add_line(&mut col, "3410", corr, v);
            continue;
        }
        let mut keep_line = false;
        let mut line: String = match &item {
            Some(it) if it.kind == Some(CashFlowKind::Internal) => {
                keep_line = true;
                mismatch.push((it.name.clone(), corr.to_string(), g.amount, e.recorder_id));
                if receipt { "3095" } else { "3190" }.to_string()
            }
            Some(it) => {
                let line = match it.code.as_str() {
                    // Compatibility items resolved by the corresponding account.
                    "loans" => {
                        if corr.starts_with(engine::acc::OTHER_LONG_TERM_RECEIVABLES.code())
                            || corr.starts_with(engine::acc::OTHER_DEBTORS.code())
                        {
                            if receipt { "3230" } else { "3275" }.to_string()
                        } else if receipt {
                            "3305".to_string()
                        } else {
                            "3350".to_string()
                        }
                    }
                    _ => {
                        let l = if receipt { &it.line_in } else { &it.line_out };
                        if l.is_empty() {
                            // saturate: with no item line and no inference, use «Інші надходження»
                            // 3095 / «Інші платежі» 3190 (diagnostic cash_flow_item_missing)
                            infer(corr, receipt)
                                // saturate: with no item line and no inference, use «Інші
                                // надходження» 3095 / «Інші платежі» 3190
                                .unwrap_or(if receipt { "3095" } else { "3190" })
                                .to_string()
                        } else {
                            l.clone()
                        }
                    }
                };
                if !matches!(it.activity, Some(CashFlowActivity::Operating) | None) {
                    keep_line = true;
                }
                line
            }
            None => match infer(corr, receipt) {
                Some(l) => {
                    let e2 =
                        inferred
                            .entry(l.to_string())
                            .or_insert((Amount::ZERO, 0, e.recorder_id));
                    e2.0 += g.amount;
                    e2.1 += 1;
                    l.to_string()
                }
                None => {
                    missing.push((g.amount, e.recorder_id, receipt));
                    if receipt { "3095" } else { "3190" }.to_string()
                }
            },
        };
        // Interest paid (Дт 684) on a loan used in operating activity does not go to 3360
        // «Витрачання на сплату відсотків» (МР № 433 п. 4.33: that line is only for borrowed
        // capital used in financing activity) but to 3190 «Інші витрачання», because form № 3 has
        // no line for the interest of operating activity (п. 4.6.25, 4.7.11).
        if !receipt
            && line == "3360"
            && corr.starts_with(INTEREST_ACCOUNT)
            && cache.interest_activity(ctx, &chart, corr, corr_sub)? == InterestActivity::Operating
        {
            line = "3190".to_string();
            keep_line = true;
        }
        // An operating line (section I) under a contract of investing activity moves to 3205 / 3260
        // (НП(С)БО 1, розд. I: придбання і реалізація необоротних активів).
        if !keep_line
            && line.as_str() < "3200"
            && cache.contract_activity(ctx, &chart, corr, corr_sub)? == CashFlowActivity::Investing
        {
            line = if receipt { "3205" } else { "3260" }.to_string();
        }
        add_line(&mut col, &line, corr, g.amount);
        // «у тому числі» lines: taxes by the tax of the corresponding account (641, 642)
        if corr.starts_with(engine::acc::TAXES.code())
            || corr.starts_with(engine::acc::MANDATORY_PAYMENTS.code())
        {
            let code = cache.codes.of(ctx, &chart, corr, corr_sub, "tax")?;
            match line.as_str() {
                "3115" => {
                    let memo = match code.as_deref() {
                        Some(PROFIT_TAX_ITEM) => "3116",
                        Some("vat") => "3117",
                        _ => "3118",
                    };
                    add_line(&mut col, memo, corr, g.amount);
                }
                "3005" if code.as_deref() == Some("vat") => {
                    add_line(&mut col, "3006", corr, g.amount)
                }
                _ => {}
            }
        }
        if item.as_ref().is_some_and(|i| i.memo == "3011") && line == "3010" {
            add_line(&mut col, "3011", corr, g.amount);
        }
    }
    // overdraft: credit balances of 31 by bank account are not cash (line 1600)
    let overdraft = |date: NaiveDate| -> Result<Amount> {
        if ctx.account(engine::acc::BANK_ACCOUNTS.code())?.is_none() {
            return Ok(Amount::ZERO);
        }
        Ok(ctx
            .account_balance(
                org,
                &AccountQuery::new(engine::acc::BANK_ACCOUNTS.code()).by_subconto(1),
                MomentBound::end_of_day(date),
            )?
            .iter()
            .map(|r| r.cr)
            .sum())
    };
    let before = from
        .pred_opt()
        .ok_or_else(|| Error::internal(format!("немає дня перед {from}")))?;
    let d_overdraft = overdraft(to)? - overdraft(before)?;
    if d_overdraft.is_positive() {
        add_line(
            &mut col,
            "3305",
            engine::acc::BANK_ACCOUNTS.code(),
            d_overdraft,
        );
    } else if d_overdraft.is_negative() {
        add_line(
            &mut col,
            "3350",
            engine::acc::BANK_ACCOUNTS.code(),
            -d_overdraft,
        );
    }
    // Add the cash flows of the months before the start of the books on their lines. The beginning
    // of the year is then the cash on 1 January, that is, the opening balances less these flows.
    let pre_net = match pre_start {
        Some(pre) => pre_start_flows(ctx, &mut cache, pre, from, &mut col)?,
        None => Amount::ZERO,
    };
    let begin = cash_begin + opening_cash - pre_net;
    if pre_start.is_some() && begin.is_negative() {
        col.diagnostics.push(
            Notice::new(
                N::PreStartCashNegative,
                format!(
                    "Залишок коштів на {} вийшов від'ємним ({}): вступні залишки коштів {} мінус рух коштів до початку обліку {}",
                    kernel::format_date_ua(from),
                    money(begin),
                    money(cash_begin + opening_cash),
                    money(pre_net)
                ),
            )
            .cause("Рух коштів до початку обліку внесено не повністю або з помилкою")
            .into(),
        );
    }
    col.values.insert("3405".into(), begin);
    for l in ed.value_lines() {
        col.values.entry(l.code.clone()).or_default();
    }
    apply_formulas(&ed.lines, &mut col.values);
    // diagnostics
    for (line, (amount, n, doc)) in inferred {
        col.diagnostics.push(
            Notice::new(
                N::CashFlowItemInferred,
                format!(
                    "Рядок {line}: {n} рух(и) коштів без статті руху грошових коштів на суму {} — рядок визначено за кореспондуючим рахунком",
                    money(amount)
                ),
            )
            .link(Link::Document { id: doc })
            .into(),
        );
    }
    for (amount, doc, receipt) in missing {
        col.diagnostics.push(
            Notice::new(
                N::CashFlowItemMissing,
                format!(
                    "Рух коштів {} без статті руху грошових коштів і без типової кореспонденції показано в рядку {}",
                    money(amount),
                    if receipt { "3095 «Інші надходження»" } else { "3190 «Інші витрачання»" }
                ),
            )
            .link(Link::Document { id: doc })
            .into(),
        );
    }
    for (item, corr, amount, doc) in mismatch {
        col.diagnostics.push(
            Notice::new(
                N::CashFlowInternalMismatch,
                format!(
                    "Стаття «{item}», але кореспонденція з рахунком {corr} ({}): оберіть статтю руху коштів",
                    money(amount)
                ),
            )
            .cause("Перекази між власними рахунками — це рух між рахунками грошових коштів; кореспонденція з іншим рахунком — реальний рух коштів")
            .link(Link::Document { id: doc })
            .into(),
        );
    }
    cache.contract_diagnostics(&mut col.diagnostics);
    let end = col.value("3415");
    if end != cash_end {
        col.diagnostics.push(
            Notice::new(
                N::CashFlowBalanceMismatch,
                format!(
                    "Рядок 3415 «Залишок коштів на кінець року» {} не дорівнює рядку 1165 балансу {} (різниця {})",
                    money(end),
                    money(cash_end),
                    money(end - cash_end)
                ),
            )
            .cause("Рахунок грошових коштів не потрапив до звіту або рахунок рядка 1165 не належить до грошових коштів")
            .into(),
        );
    }
    Ok(col)
}

/// Accounts of non-cash non-operating corresponding entries excluded from the changes of the
/// working capital lines («Правило Δ для оборотних статей»).
const NON_OPERATING_CORR: &[&str] = &[
    engine::acc::OPENING_BALANCES.code(),
    engine::acc::FIXED_ASSETS.code(),
    engine::acc::OTHER_TANGIBLE_ASSETS.code(),
    engine::acc::INTANGIBLE_ASSETS.code(),
    engine::acc::DEPRECIATION.code(),
    engine::acc::LONG_TERM_INVESTMENTS.code(),
    engine::acc::CAPITAL_INVESTMENTS.code(),
    engine::acc::LONG_TERM_BIOLOGICAL_ASSETS.code(),
    engine::acc::DEFERRED_TAX_ASSETS.code(),
    engine::acc::LONG_TERM_RECEIVABLES.code(),
    engine::acc::GOODWILL.code(),
    engine::acc::REGISTERED_CAPITAL.code(),
    engine::acc::REVALUATION_CAPITAL.code(),
    engine::acc::ADDITIONAL_CAPITAL.code(),
    engine::acc::RESERVE_CAPITAL.code(),
    engine::acc::RETAINED_EARNINGS.code(),
    engine::acc::WITHDRAWN_CAPITAL.code(),
    engine::acc::UNPAID_CAPITAL.code(),
    engine::acc::LONG_TERM_LOANS.code(),
    engine::acc::LONG_TERM_BILLS_ISSUED.code(),
    engine::acc::BONDS.code(),
    engine::acc::LONG_TERM_LEASE_LIABILITIES.code(),
    engine::acc::DEFERRED_TAX_LIABILITIES.code(),
    engine::acc::OTHER_LONG_TERM_LIABILITIES.code(),
    engine::acc::SHORT_TERM_LOANS.code(),
    engine::acc::CURRENT_PORTION_OF_LONG_TERM_DEBT.code(),
    engine::acc::DIVIDENDS_PAYABLE.code(),
    engine::acc::ACCRUED_INTEREST.code(),
];

/// A line of form 3-н with the account lines of form 1 that form it (sign, line) and its sign.
type ExpandedLine<'a> = (&'a str, Vec<(i64, String)>, i64);

/// The balance sheet lines (form 1) of each working capital line of form 3-н:
/// `(line of 3-н, balance lines, sign)`. The sign is −1 for assets (an increase reduces the cash)
/// and +1 for liabilities.
const WORKING_CAPITAL: &[(&str, &[&str], i64)] = &[
    ("3551", &["1100"], -1),
    ("3552", &["1110"], -1),
    ("3553", &["1125"], -1),
    ("3554", &["1130", "1135", "1140", "1145", "1155"], -1),
    ("3556", &["1170"], -1),
    ("3557", &["1190"], -1),
    ("3561", &["1615"], 1),
    ("3562", &["1620"], 1),
    ("3563", &["1625"], 1),
    ("3564", &["1630"], 1),
    // 3566 — доходи майбутніх періодів, 3567 — інші поточні зобов'язання (НП(С)БО 1,
    // додаток 3, ред. наказу № 624 від 07.11.2023; коду 3565 немає)
    ("3566", &["1665"], 1),
    ("3567", &["1635", "1640", "1645", "1690"], 1),
];

/// Income and expense accounts whose turnovers line 3520 of form 3-н takes out of the result
/// (the non-operating and non-cash items; 712 / 943 — only the sale of non-current assets).
const RESULT_IN_3520: &[&str] = &[
    engine::acc::EQUITY_PARTICIPATION_INCOME.code(),
    engine::acc::FINANCIAL_INVESTMENT_SALES_INCOME.code(),
    engine::acc::IMPAIRMENT_REVERSAL_INCOME.code(),
    engine::acc::DONATED_ASSETS_INCOME.code(),
    engine::acc::OTHER_INCOME_ITEMS.code(),
    engine::acc::EQUITY_PARTICIPATION_LOSSES.code(),
    engine::acc::COST_OF_INVESTMENTS_SOLD.code(),
    engine::acc::IMPAIRMENT_LOSSES.code(),
    engine::acc::NONCURRENT_ASSET_MARKDOWN.code(),
    engine::acc::NONCURRENT_ASSET_WRITE_OFF.code(),
];

/// The «у тому числі» line of 3520 an account of [`RESULT_IN_3520`] goes to (НП(С)БО 1, додаток
/// 3 «Перелік додаткових статей», ред. наказу № 624 від 07.11.2023): 3521 участь у
/// капіталі (72, 96), 3523 реалізація необоротних активів, утримуваних для продажу (712 / 943 зі
/// статтями продажу і вибуття — П(С)БО 27: необоротні активи продаються через 286; unverified), 3524
/// реалізація фінансових інвестицій (741, 971), 3526 зменшення (відновлення) корисності (742,
/// 972). 3522 «зміна справедливої вартості» не має своєї статті серед них (unverified); 745, 746,
/// 975, 976 — лише в 3520.
fn line_3520_detail(prefix: &str) -> Option<&'static str> {
    Some(match prefix {
        "72" | "96" => "3521",
        "712" | "943" => "3523",
        "741" | "971" => "3524",
        "742" | "972" => "3526",
        _ => return None,
    })
}

/// «Розрахунки за нарахованими відсотками» (Інструкція № 291): the interest paid is its debit.
const INTEREST_ACCOUNT: &str = engine::acc::ACCRUED_INTEREST.code();

/// Accounts left out of the working capital entirely: dividends payable (shown in 3355) and
/// interest payable (expense added back in 3540, payments in 3360 / 3585).
const WC_EXCLUDED_ACCOUNTS: &[&str] = &[
    engine::acc::DIVIDENDS_PAYABLE.code(),
    engine::acc::ACCRUED_INTEREST.code(),
];

type Key = (String, [Option<String>; 3]);

/// The account lines of a balance sheet line with their signs: a formula line is replaced by
/// its components (form 1: 1100 = 1101 + 1102 + 1103 + 1104).
fn expand_line(ed: &Edition, line: &str, sign: i64, out: &mut Vec<(i64, String)>, depth: usize) {
    match ed.formula(line) {
        Some(terms) if depth < 16 => {
            for (k, c) in terms {
                expand_line(ed, &c, sign * k, out, depth + 1);
            }
        }
        _ => out.push((sign, line.to_string())),
    }
}

/// Inputs of the indirect method.
pub struct IndirectInputs<'a> {
    pub entries: &'a [StoredGlEntry],
    pub period: (NaiveDate, NaiveDate),
    /// Form 1 edition (the working capital lines and its mapping).
    pub balance: &'a Edition,
    /// Ф2 2290 (signed result before tax) and 2250 (financial expenses), exact.
    pub result_before_tax: Amount,
    pub finance_costs: Amount,
    pub direct: &'a StatementColumn,
    pub policy: &'a StatementsPolicy,
    /// Exact line 1165 of the balance sheet at the end of the period.
    pub cash_end: Amount,
}

/// Form № 3-н for `from..=to`: values signed (+ надходження, − видаток).
pub fn indirect(
    ctx: &ReadCtx<'_>,
    org: &Id,
    inp: &IndirectInputs<'_>,
    ed: &Edition,
) -> Result<StatementColumn> {
    let (from, to) = inp.period;
    let before = from
        .pred_opt()
        .ok_or_else(|| Error::internal(format!("немає дня перед {from}")))?;
    let chart = ctx.chart()?;
    let mut cache = Cache::new(org, to);
    let mut col = StatementColumn::default();
    col.values.insert("3500".into(), inp.result_before_tax);
    // 3505, depreciation, is the credit turnover of 13 except write-offs, revaluation and the
    // impairment losses (Дт 972: П(С)БО 28). The latter are added back in 3520 with the other
    // non-operating expenses, so counting them here as well would add them twice.
    let mut dep = Amount::ZERO;
    if ctx.account(engine::acc::DEPRECIATION.code())?.is_some() {
        for r in ctx.movement_turnovers(org, &engine::acc::DEPRECIATION.account(), from, to)? {
            if [
                engine::acc::FIXED_ASSETS.code(),
                engine::acc::OTHER_TANGIBLE_ASSETS.code(),
                engine::acc::INTANGIBLE_ASSETS.code(),
                engine::acc::DEPRECIATION.code(),
                engine::acc::REVALUATION_CAPITAL.code(),
                engine::acc::FINANCIAL_RESULTS.code(),
                engine::acc::IMPAIRMENT_LOSSES.code(),
            ]
            .iter()
            .any(|p| r.corr().starts_with(p))
            {
                continue;
            }
            dep += r.cr();
        }
    }
    col.add("3505", "13", dep);
    // 3510 is the change of provisions (47, credit balance) from the entries of the period. Opening
    // balances entered in the period (Дт / Кт 00) are left out, because they are not a change of
    // the year; the working capital lines and the cash at the beginning (3405) treat them the same
    // way.
    let mut provisions = Amount::ZERO;
    for e in inp.entries {
        let g = &e.entry;
        if is_opening_entry(g) {
            continue;
        }
        match (
            g.dr.starts_with(engine::acc::PROVISIONS.code()),
            g.cr.starts_with(engine::acc::PROVISIONS.code()),
        ) {
            (false, true) => provisions += g.amount,
            (true, false) => provisions -= g.amount,
            _ => {}
        }
    }
    col.add("3510", "47", provisions);
    // 3515: unrealized exchange differences (step fx, or entries of the fx item on cash)
    // 3520: non-operating results and other non-cash items
    // 3580 / 3585: profit tax and interest paid
    let mut codes = SubCodes::default();
    let mut interest_paid = Amount::ZERO;
    for e in inp.entries {
        let g = &e.entry;
        let mut fx_entry = e.source == FX_REVALUATION;
        for (a, sub) in [(&g.dr, &g.dr_sub), (&g.cr, &g.cr_sub)] {
            if fx_entry || !is_cash(a) {
                continue;
            }
            if let Some(id) = chart
                .get(a)
                .and_then(|x| x.subconto_index("cash_flow_item"))
                .and_then(|i| sub.get(i).cloned().flatten())
            {
                fx_entry = cache
                    .item(ctx, &id)?
                    .is_some_and(|it| it.kind == Some(CashFlowKind::Fx));
            }
        }
        if fx_entry {
            if FX_ACCOUNTS[..2].iter().any(|p| g.cr.starts_with(p)) {
                col.add("3515", &g.cr, -g.amount);
            }
            if FX_ACCOUNTS[2..].iter().any(|p| g.dr.starts_with(p)) {
                col.add("3515", &g.dr, g.amount);
            }
        }
        if is_cash(&g.cr) && !is_cash(&g.dr) {
            if g.dr.starts_with(engine::acc::TAXES.code())
                && codes.of(ctx, &chart, &g.dr, &g.dr_sub, "tax")?.as_deref()
                    == Some(PROFIT_TAX_ITEM)
            {
                col.add("3580", &g.dr, g.amount);
            }
            // Line 3585 takes the interest on loans used in operating activity; the rest stays in
            // 3360 of section III (taken from the direct method).
            if g.dr.starts_with(INTEREST_ACCOUNT)
                && cache.interest_activity(ctx, &chart, &g.dr, &g.dr_sub)?
                    == InterestActivity::Operating
            {
                interest_paid += g.amount;
            }
        }
    }
    // 3520: −(non-operating income) + (non-operating expenses), without the closing to 79
    let non_cash = [
        ("72", -1, None),
        ("741", -1, None),
        ("742", -1, None),
        ("745", -1, None),
        ("746", -1, None),
        ("96", 1, None),
        ("971", 1, None),
        ("972", 1, None),
        ("975", 1, None),
        ("976", 1, None),
        // Keep in step with RESULT_IN_3520.
        ("712", -1, Some(("income_item", "asset_sale"))),
        ("943", 1, Some(("expense_item", "asset_disposal"))),
    ];
    for (prefix, sign, filter) in non_cash {
        if ctx.account(prefix)?.is_none() {
            continue;
        }
        let q = engine::gl::CorrQuery::new(prefix, from, to).by_subconto(3);
        for r in ctx.movement_turnovers_by_subconto(org, &q)? {
            if r.corr().starts_with(engine::acc::FINANCIAL_RESULTS.code()) {
                continue;
            }
            if let Some((kind, code)) = filter
                && codes
                    .of(ctx, &chart, r.account(), r.sub(), kind)?
                    .as_deref()
                    != Some(code)
            {
                continue;
            }
            // income: credit − debit (taken with −); expense: debit − credit (with +)
            let v = if sign < 0 {
                -(r.cr() - r.dr())
            } else {
                r.dr() - r.cr()
            };
            col.add("3520", r.account(), v);
            if let Some(memo) = line_3520_detail(prefix) {
                col.add(memo, r.account(), v);
            }
        }
    }
    col.add("3540", "95", inp.finance_costs);
    if !interest_paid.is_zero() {
        col.add("3585", INTEREST_ACCOUNT, interest_paid);
    }
    // working capital
    let begin = balance_parts(ctx, org, before, inp.balance)?;
    let end = balance_parts(ctx, org, to, inp.balance)?;
    // The working capital lines of form 1 as the account lines that form them (1100 = 1101 + 1102 +
    // 1103 + 1104), with their signs.
    let expanded: Vec<ExpandedLine<'_>> = WORKING_CAPITAL
        .iter()
        .map(|(line3n, lines, sign)| {
            let mut parts = Vec::new();
            for l in *lines {
                expand_line(inp.balance, l, 1, &mut parts, 0);
            }
            (*line3n, parts, *sign)
        })
        .collect();
    let wc_owned: Vec<String> = expanded
        .iter()
        .flat_map(|(_, parts, _)| parts.iter().map(|(_, l)| l.clone()))
        .collect();
    let wc_lines: Vec<&str> = wc_owned.iter().map(String::as_str).collect();
    // Line of a balance part: by the rule and the side of the balance.
    let mut line_of_key: HashMap<Key, (String, String, Side)> = HashMap::new();
    let mut by_line: BTreeMap<String, Amount> = BTreeMap::new();
    let excluded_key =
        |codes: &mut SubCodes, p_account: &str, sub: &[Option<String>; 3]| -> Result<bool> {
            Ok(WC_EXCLUDED_ACCOUNTS
                .iter()
                .any(|a| p_account.starts_with(a))
                || ((p_account.starts_with(engine::acc::TAXES.code())
                    || p_account.starts_with(engine::acc::MANDATORY_PAYMENTS.code()))
                    && codes.of(ctx, &chart, p_account, sub, "tax")?.as_deref()
                        == Some(PROFIT_TAX_ITEM)))
        };
    for (parts, sign) in [(&begin, -1i64), (&end, 1)] {
        for p in parts.iter() {
            if excluded_key(&mut codes, &p.account, &p.sub)? {
                continue;
            }
            let Some(rule) = inp.balance.try_map_rule(&p.account, |kind| {
                codes.of(ctx, &chart, &p.account, &p.sub, kind)
            })?
            else {
                continue;
            };
            for (line, dr, cr) in [
                (&rule.dr_line, p.dr, Amount::ZERO),
                (&rule.cr_line, Amount::ZERO, p.cr),
            ] {
                if dr.is_zero() && cr.is_zero() {
                    continue;
                }
                // saturate: a line of the mapping outside the balance has the normal side of
                // `Side::default()`; the working capital lines below are lines of the balance
                let normal = inp.balance.line(line).map(|l| l.normal).unwrap_or_default();
                let v = crate::queries::compute::signed_by(normal, dr, cr);
                if wc_lines.contains(&line.as_str()) {
                    *by_line.entry(line.clone()).or_default() += if sign < 0 { -v } else { v };
                }
            }
            if p.dr == p.cr {
                continue;
            }
            let side = if p.dr > p.cr { Side::Dr } else { Side::Cr };
            let key = (p.account.clone(), p.sub.clone());
            if sign > 0 || !line_of_key.contains_key(&key) {
                line_of_key.insert(key, (rule.dr_line.clone(), rule.cr_line.clone(), side));
            }
        }
    }
    // Excluded entries: take their effect on the working capital lines out.
    // saturate: every account of the books is in the chart (the ledger checks it on writing); a
    // missing one would have no analytics to key by
    let levels = |account: &str| chart.get(account).map(|a| a.subconto.len()).unwrap_or(0);
    let key_of = |account: &str, sub: &[Option<String>; 3]| -> Key {
        let n = crate::queries::compute::needs_split(inp.balance, &chart, account)
            .or_else(|| {
                chart
                    .get(account)
                    .filter(|a| a.kind == AccountKind::ActivePassive)
                    .map(|_| levels(account))
            })
            // saturate: the balance of an account that is neither split nor active-passive is not
            // keyed by analytics
            .unwrap_or(0);
        let mut s: [Option<String>; 3] = Default::default();
        for (i, v) in sub.iter().enumerate().take(n) {
            s[i] = v.clone();
        }
        (account.to_string(), s)
    };
    for e in inp.entries {
        let g = &e.entry;
        let sides = [
            (&g.dr, &g.dr_sub, &g.cr, &g.cr_sub, true),
            (&g.cr, &g.cr_sub, &g.dr, &g.dr_sub, false),
        ];
        let mut contract_non_operating = false;
        for (a, s, _, _, _) in &sides {
            contract_non_operating |=
                cache.contract_activity(ctx, &chart, a, s)? != CashFlowActivity::Operating;
        }
        for (account, sub, corr, corr_sub, debit) in sides {
            if account.is_empty() || excluded_key(&mut codes, account, sub)? {
                continue;
            }
            // Sale of non-current assets: its result is taken out in 3520 and the proceeds are in
            // 3205 / 3200, so the receivable and the VAT of the sale are not working capital. An
            // operating income or expense accrued under a non-operating contract (the minimum-base
            // VAT of a sale of a non-current asset, Дт 949 Кт 643; a service expensed under an
            // investing contract, Дт 92 Кт 631) is in the result 3500 and is not taken out in 3520.
            // Its settlement therefore stays in the working capital, or the result would lose it.
            let operating_result = matches!(corr.chars().next(), Some('7' | '8' | '9'))
                && !corr.starts_with(engine::acc::FINANCIAL_RESULTS.code())
                && !RESULT_IN_3520.iter().any(|p| corr.starts_with(p));
            let non_operating = (contract_non_operating && !operating_result)
                || NON_OPERATING_CORR.iter().any(|p| corr.starts_with(p))
                || is_asset_sale(ctx, &chart, &mut codes, corr, corr_sub)?;
            if !non_operating {
                continue;
            }
            let key = key_of(account, sub);
            let (dr_line, cr_line, side) = match line_of_key.get(&key) {
                Some(x) => x.clone(),
                None => {
                    let Some(rule) = inp
                        .balance
                        .try_map_rule(account, |kind| codes.of(ctx, &chart, account, sub, kind))?
                    else {
                        continue;
                    };
                    (rule.dr_line.clone(), rule.cr_line.clone(), Side::Cr)
                }
            };
            let line = if side == Side::Dr { dr_line } else { cr_line };
            if !wc_lines.contains(&line.as_str()) {
                continue;
            }
            // saturate: `line` is a working capital line, a line of the balance (checked above)
            let normal = inp
                .balance
                .line(&line)
                .map(|l| l.normal)
                // saturate: `line` is a working capital line, a line of the balance
                .unwrap_or_default();
            let effect = match (normal, debit) {
                (Side::Dr, true) | (Side::Cr, false) => g.amount,
                _ => -g.amount,
            };
            *by_line.entry(line).or_default() -= effect;
        }
    }
    for (line3n, parts, sign) in &expanded {
        let mut delta = Amount::ZERO;
        for (k, l) in parts {
            // saturate: a working capital line with no change in the year has no part
            let part = by_line.get(l).copied().unwrap_or_default();
            let part = if *k < 0 { -part } else { part };
            delta += part;
            col.add(line3n, l, if *sign < 0 { -part } else { part });
        }
        let v = if *sign < 0 { -delta } else { delta };
        col.values.entry((*line3n).to_string()).or_insert(v);
    }
    // Sections II–III and the totals from the direct method.
    for l in ed.value_lines() {
        let c = l.code.as_str();
        let in_ii_iii = ("3200".."3400").contains(&c);
        if in_ii_iii || matches!(c, "3405" | "3410") {
            col.values.insert(c.to_string(), inp.direct.value(c));
            if let Some(cs) = inp.direct.contributions.get(c) {
                col.contributions.insert(c.to_string(), cs.clone());
            }
        }
        col.values.entry(c.to_string()).or_default();
    }
    apply_formulas(&ed.lines, &mut col.values);
    // C2: 3195 (indirect) = 3195 (direct, the control computation) the interest of the operating
    // loans is in 3190 of the direct method and in 3585 here
    let direct_operating = inp.direct.value("3195");
    let indirect_operating = col.value("3195");
    // наказ Мінфіну від 11.04.2013 № 476: ф. 3-н р. 3415 = ф. 1 р. 1165 (гр. 4)
    let end = col.value("3415");
    if end != inp.cash_end {
        col.diagnostics.push(
            Notice::new(
                N::CashFlowBalanceMismatch,
                format!(
                    "Рядок 3415 «Залишок коштів на кінець року» {} не дорівнює рядку 1165 балансу {} (різниця {})",
                    money(end),
                    money(inp.cash_end),
                    money(end - inp.cash_end)
                ),
            )
            .cause("Чистий рух коштів від операційної діяльності за непрямим методом (рядок 3195) не збігається з прямим розрахунком: частину операцій не віднесено до інвестиційної чи фінансової діяльності")
            .into(),
        );
    }
    if indirect_operating != direct_operating {
        col.diagnostics.push(
            Notice::new(
                N::IndirectMismatch,
                format!(
                    "Рядок 3195 за непрямим методом {} не дорівнює рядку 3195 за прямим методом {} (різниця {})",
                    money(indirect_operating),
                    money(direct_operating),
                    money(indirect_operating - direct_operating)
                ),
            )
            .cause("Негрошові операції інвестиційної або фінансової діяльності враховано як зміну оборотних статей")
            .into(),
        );
    }
    Ok(col)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cash_accounts() {
        for a in ["301", "311", "312", "333", "334", "335", "351"] {
            assert!(is_cash(a), "{a}");
        }
        // грошові документи (331, 332) і поточні фінансові інвестиції (352) — не гроші
        for a in ["331", "332", "352", "361", "641"] {
            assert!(!is_cash(a), "{a}");
        }
    }

    #[test]
    fn inference_by_corresponding_account() {
        // Дт 311 Кт 361 без статті → 3000
        assert_eq!(infer("361", true), Some("3000"));
        assert_eq!(infer("631", false), Some("3100"));
        assert_eq!(infer("661", false), Some("3105"));
        assert_eq!(infer("651", false), Some("3110"));
        assert_eq!(infer("641", false), Some("3115"));
        assert_eq!(infer("681", true), Some("3015"));
        assert_eq!(infer("601", true), Some("3305"));
        assert_eq!(infer("671", false), Some("3355"));
        assert_eq!(infer("684", false), Some("3360"));
        assert_eq!(infer("152", false), Some("3260"));
        assert_eq!(infer("732", true), Some("3025"));
        assert_eq!(infer("91", false), Some("3100"));
        assert_eq!(infer("949", false), Some("3190"));
        assert_eq!(infer("00", true), None);
    }
}
