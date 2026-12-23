//! Rules on account balances by the nature of the account:
//!
//! * `engine.balance_side_by_kind`: an active balance sheet account (classes 1–6) has no credit
//!   balance and a passive one no debit balance, per the subconto that keep a balance (a cash desk,
//!   a counterparty, an item at a warehouse, but not a cash flow or expense item); active-passive
//!   accounts keep both («розгорнуто», Інструкція № 291 субрах. 372; НП(С)БО 1 розд. IV п. 3 абз. 2
//!   — згортання неприпустиме). The kind A / П / АП is an attribute of the program's chart: the
//!   text of Інструкція № 291 does not name it **(unverified:** для кожного рахунку**)**. The rule
//!   is a warning, because the operations where a wrong side is impossible are blocked at commit by
//!   the negative balance controls: the cash desk (`engine.cash_desk_not_negative`, НБУ № 148
//!   п. 40), the stock unless the policy allows it (`engine.stock_not_negative`, НП(С)БО 9 п. 16),
//!   the bank account beyond its overdraft (`engine.bank_not_below_overdraft`). A credit balance of
//!   a bank account within its overdraft is a short-term bank loan (line 1600 of the balance
//!   sheet), not a finding. It is also a closing gate: the step «Перевірка передумов закриття»
//!   calls the rule at the end of the month it closes and reports its warnings;
//! * `engine.off_balance_not_negative`: an off-balance account (class 0, the simple system:
//!   receipts and disposals on one account, Інструкція № 291 клас 0) has no negative balance; 04
//!   «Непередбачені активи й зобов'язання» holds assets and liabilities and is left out;
//! * `engine.contra_not_exceeding_base`: a contra account is not larger than its base per key: the
//!   wear of a fixed asset (13) not larger than its cost (10, 11, 12; НП(С)БО 7 п. 4 — сума, яка
//!   амортизується, не більша за первісну вартість), the reserve of doubtful debts (38) of a
//!   counterparty not larger than its receivable (36; НП(С)БО 10 п. 7 — дебіторська заборгованість
//!   за чистою реалізаційною вартістю). A warning: a reserve may stay larger than the debt after a
//!   partial payment until the next calculation; a reserve kept for a group (без контрагента,
//!   НП(С)БО 10 п. 8 — метод коефіцієнта сумнівності) is compared with the whole receivable;
//! * `engine.opening_account_zero`: after the opening balances the auxiliary account 00 has no
//!   balance (Закон № 996-XIV ст. 9 ч. 3 абз. 1: подвійний запис — the opening balance sheet
//!   balances; 00 is not in Інструкція № 291, it is the technical account of the opening). It is a
//!   closing gate with a business outcome: the closing step «Контрольні перевірки» calls the rule,
//!   and the month does not close until the accountant adds the equity line (40x / 44) to «Введення
//!   залишків» or corrects a wrong balance. The documents themselves post, because the opening is
//!   often entered by several documents.

use crate::acc;
use crate::typed::TypedRow;
use std::collections::BTreeMap;

use kernel::{Amount, Id};
use serde::Serialize;

use super::links::value;

use super::books::balances_at;
use super::{REDACTION_996, SINCE};
use crate::accounts::AccountKind;
use crate::error::Result;
use crate::fields::Fields;
use crate::platform::closing::Link;
use crate::platform::integrity::templates::bounded::{
    Aggregate, Bound, BoundBreach, Bounded, Scope, Unkeyed, area_end,
};
use crate::platform::integrity::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

/// Subconto kinds whose sign is not judged per value although the reports show their balance, in
/// addition to the application's turnover-only kinds (a cash flow item, a movement of equity, an
/// income item: [`crate::app::SubcontoMode::TurnoverOnly`]; a balance per one of them means
/// nothing, since a cash desk receives under one cash flow item and pays under another). They are
/// an expense item (the costs of 23 by item; 39 by item), a term of a provision (47) and an article
/// of the receivables of the reserve 38. A debtor's reserve is judged as a whole: a bad debt
/// written off against it without the article (Дт 38 Кт 36) is the same reserve, and the balance
/// sheet shows a blank article in the line of `trade` (`mod-closing::doubtful_debts_reserve`).
const SIGN_FREE_KINDS: &[&str] = &["expense_item", "term", "receivable_item"];

/// Accounts whose sign per key is checked by a domain rule, at another moment or with another
/// meaning than the account kind in the chart. 661 «Розрахунки за заробітною платою» and 663
/// «Розрахунки за іншими виплатами» keep, per employee, the advance for the first half of a month
/// before it is accrued: an employee's debit balance at the end of a finished month (and at its
/// closing) is the payroll module's warning about an overpayment (Інструкція № 291 рах. 66; КЗпП
/// ст. 127 ч. 2 п. 1), and the core does not repeat it with another text at another date.
///
/// 643 «Податкові зобов'язання» (active) and 644 «Податковий кредит» (active-passive) are judged by
/// their kind like other accounts: the only thing 643 holds on its debit is the VAT of liabilities
/// booked ahead of the revenue (`crate::accounting::vat::liability`), so a credit of 643 per
/// contract is a balance on the wrong side; 644 keeps both the unconfirmed credit (debit) and the
/// credit of an advance paid (credit).
///
/// 23 «Виробництво» gets its month-end balance from the closing itself: the step «Списання рахунків
/// класу 8» brings the costs of the month from 80–84 (Інструкція № 291 клас 8 абз. 5 — «з
/// щомісячним списанням сальдо рахунків у кореспонденції з рахунком 23»), the overhead comes from
/// 91, and the output credited at the planned cost during the month (НП(С)БО 9 п. 21) is adjusted
/// to the actual cost. Before these steps a credit balance of 23 is the planned output running
/// ahead of the costs, not an error (otherwise «Перевірка передумов закриття» would warn every
/// month under «Класи 8 і 9»); after them the sign of 23 by division and product is the rule
/// `engine.wip_not_credit` of the step «Контрольні перевірки».
const SIGN_OWNED_BY_DOMAIN: &[&str] = &[
    acc::WAGES.code(),
    acc::OTHER_EMPLOYEE_PAYMENTS.code(),
    acc::PRODUCTION.code(),
];

/// How many leading subconto of an account keep a balance (before the first turnover kind).
fn holder_levels(app: &crate::app::App, kinds: &[String]) -> usize {
    kinds
        .iter()
        .position(|k| app.is_turnover_only(k) || SIGN_FREE_KINDS.contains(&k.as_str()))
        // saturate: no such kind found, so all kinds of the key
        .unwrap_or(kinds.len())
}

/// Balances `(account, key of the subconto that keep a balance) → net`.
type HolderBalances = BTreeMap<(String, Vec<Option<String>>), Amount>;

/// The balance of each leaf account of an organization at the end of the checked area, per the
/// subconto that keep a balance.
fn holder_balances(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<HolderBalances> {
    let mut out = HolderBalances::new();
    for row in balances_at(ctx, org, area, "", 3)? {
        let Some(acc) = ctx.chart.get(&row.account) else {
            continue;
        };
        let n = holder_levels(ctx.read.app(), &acc.subconto).min(3);
        let key: Vec<Option<String>> = row.sub[..n]
            .iter()
            .map(|s| s.clone().filter(|v| !v.is_empty()))
            .collect();
        *out.entry((row.account.clone(), key)).or_default() += row.net();
    }
    out.retain(|_, net| !net.is_zero());
    Ok(out)
}

/// «Склад: Основний; Номенклатура: Цукор» of a key of an account.
fn key_text(ctx: &CheckCtx<'_>, account: &str, key: &[Option<String>]) -> String {
    let Some(acc) = ctx.chart.get(account) else {
        return String::new();
    };
    let app = ctx.read.app();
    acc.subconto
        .iter()
        .zip(key)
        .map(|(kind, v)| {
            let label = app
                .subconto_kind(kind)
                // saturate: a kind of analytics the application has not is named by its code
                .map_or(kind.clone(), |k| k.label.clone());
            // saturate: a blank value of the key is shown as «—»
            let shown = v.as_deref().map_or("—".to_string(), |v| ctx.name(v));
            format!("{label}: {shown}")
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn card(org: &Id, account: &str, area: &Area) -> Link {
    super::links::account_card(org, area.from, area.to, account)
}

/// The key of a finding about an account balance by its subconto.
#[derive(Serialize)]
struct AccountKey<'a, K: Serialize> {
    account: &'a str,
    key: K,
}

/// The details of an `engine.balance_side_by_kind` finding.
#[derive(Serialize)]
struct SideFigures<'a, K: Serialize> {
    account: &'a str,
    key: K,
    kind: &'a str,
    balance: Amount,
}

/// The details of an `engine.off_balance_not_negative` finding.
#[derive(Serialize)]
struct BalanceFigures<'a, K: Serialize> {
    account: &'a str,
    key: K,
    balance: Amount,
}

/// The key of `engine.contra_not_exceeding_base`.
#[derive(Serialize)]
struct ContraKey<'a> {
    contra: &'a str,
    key: Option<String>,
}

/// The details of an `engine.contra_not_exceeding_base` finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ContraFigures<'a> {
    contra: &'a str,
    base: &'a [&'a str],
    key: Option<String>,
    contra_balance: Amount,
    base_balance: Amount,
}

/// The key of `engine.opening_account_zero`.
#[derive(Serialize)]
struct OpeningKey {
    account: &'static str,
}

/// The details of an `engine.opening_account_zero` finding.
#[derive(Serialize)]
struct OpeningFigures {
    account: &'static str,
    balance: Amount,
}

/// Whether the bank account `holder` has «Овердрафт» with a limit that covers `credit`
/// (Інструкція № 291 рах. 31; НП(С)БО 1 розд. IV п. 3 абз. 2, ф. № 1 р. 1600).
fn overdraft_covers(ctx: &CheckCtx<'_>, holder: Option<&str>, credit: Amount) -> Result<bool> {
    let Some(item) = crate::stored_id(holder, "аналітика «Банківський рахунок» проводки")?
        .map(|id| ctx.read.catalog_item_opt(&id))
        .transpose()?
        .flatten()
    else {
        return Ok(false);
    };
    let limit = item
        .data
        .opt_amount("overdraftLimit")?
        // saturate: a holder without an overdraft has a limit of zero
        .unwrap_or(Amount::ZERO);
    Ok(item
        .data
        .read_or_default(crate::accounting::cash::BankAccountData::F.overdraft)?
        && credit <= limit)
}

/// `engine.balance_side_by_kind`.
pub struct BalanceSideByKind;

impl Invariant for BalanceSideByKind {
    fn code(&self) -> &str {
        "engine.balance_side_by_kind"
    }

    fn label(&self) -> &str {
        "Сальдо рахунку з боку, що відповідає його виду"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291 (вид рахунку — активний, пасивний, активно-пасивний; субрах. 372 — розгорнуте сальдо) (норму ще звіряємо); НП(С)БО 1 розд. IV п. 3 абз. 2 (згортання статей неприпустиме)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "НП(С)БО 1 «Загальні вимоги до фінансової звітності»",
                "розд. IV п. 3 абз. 2",
                2025,
                12,
                23,
            ))
            .also(Basis::new("Інструкція № 291", "вид рахунку, субрах. 372"))
            .area("balance")
            .level(Level::L3)
            // The step «Перевірка передумов закриття» (`period_checks`) calls the rule at the end
            // of the month it closes; the rule is a warning.
            .gate(Gate::Close)
            .outcome(Outcome::Warn)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for ((account, key), net) in holder_balances(ctx, org, area)? {
            let Some(acc) = ctx.chart.get(&account) else {
                continue;
            };
            // saturate: an empty code of an account has no class: «0», judged by no rule
            let class = account.chars().next().unwrap_or('0');
            if acc.off_balance
                || !('1'..='6').contains(&class)
                || SIGN_OWNED_BY_DOMAIN
                    .iter()
                    .any(|a| ctx.chart.is_under(&account, a))
            {
                continue;
            }
            let wrong = match acc.kind {
                AccountKind::Active => net.is_negative(),
                AccountKind::Passive => net.is_positive(),
                AccountKind::ActivePassive => false,
            };
            if !wrong {
                continue;
            }
            // A current account within its overdraft: a short-term bank loan.
            if acc.kind == AccountKind::Active
                && ctx
                    .chart
                    .is_under(&account, crate::acc::BANK_ACCOUNTS.code())
                && overdraft_covers(ctx, key.first().cloned().flatten().as_deref(), -net)?
            {
                continue;
            }
            let text = key_text(ctx, &account, &key);
            let place = if text.is_empty() {
                String::new()
            } else {
                format!(" ({text})")
            };
            let (side, kind, cause, fix) = if net.is_negative() {
                (
                    "Кредитове",
                    "активному",
                    "Активний рахунок не може мати кредитового залишку: імовірно, списання відображено раніше за надходження",
                    "Відкрийте картку рахунку, знайдіть операцію, після якої сальдо стало кредитовим, і виправте документ",
                )
            } else {
                (
                    "Дебетове",
                    "пасивному",
                    "Пасивний рахунок не може мати дебетового залишку: імовірно, це переплата чи аванс, які слід показати як дебіторську заборгованість",
                    "Перевірте операції за карткою рахунку; переплату чи аванс перекласифікуйте (наприклад, дебетове сальдо 661 — у 375 чи 377)",
                )
            };
            out.push(
                Finding::new(format!(
                    "{side} сальдо {} на {kind} рахунку {account} «{}»{place}",
                    crate::accounting::format::money(net.abs()),
                    acc.name
                ))
                .key(value(&AccountKey {
                    account: &account,
                    key: &key,
                }))
                .magnitude(net.decimal().abs())
                .cause(cause)
                .fix(fix)
                .link(card(org, &account, area))
                .details(value(&SideFigures {
                    account: &account,
                    key: &key,
                    kind: acc.kind.code(),
                    balance: net,
                })),
            );
        }
        Ok(())
    }
}

/// `engine.off_balance_not_negative`.
pub struct OffBalanceNotNegative;

impl Invariant for OffBalanceNotNegative {
    fn code(&self) -> &str {
        "engine.off_balance_not_negative"
    }

    fn label(&self) -> &str {
        "Залишок позабалансового рахунку не від'ємний"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291 клас 0 (облік за простою системою: надходження і вибуття на одному позабалансовому рахунку)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("Інструкція № 291", "клас 0", 2025, 12, 23))
            .area("balance")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for ((account, key), net) in holder_balances(ctx, org, area)? {
            let Some(acc) = ctx.chart.get(&account) else {
                continue;
            };
            if !acc.off_balance
                || !net.is_negative()
                || ctx
                    .chart
                    .is_under(&account, crate::acc::CONTINGENCIES.code())
            {
                continue;
            }
            let text = key_text(ctx, &account, &key);
            let place = if text.is_empty() {
                String::new()
            } else {
                format!(" ({text})")
            };
            out.push(
                Finding::new(format!(
                    "Від'ємний залишок {} на позабалансовому рахунку {account} «{}»{place}",
                    crate::accounting::format::money(net),
                    acc.name
                ))
                .key(value(&AccountKey {
                    account: &account,
                    key: &key,
                }))
                .magnitude(net.decimal().abs())
                .cause("На позабалансовому рахунку вибуття перевищило надходження")
                .fix("Перевірте операції за карткою рахунку: імовірно, бракує запису про надходження або вибуття записано двічі")
                .link(card(org, &account, area))
                .details(value(&BalanceFigures {
                    account: &account,
                    key: &key,
                    balance: net,
                })),
            );
        }
        Ok(())
    }
}

/// The accounts whose cost is depreciated: 10, 11, 12 (Інструкція № 291; НП(С)БО 7 п. 4).
const DEPRECIABLE: &[&str] = &[
    acc::FIXED_ASSETS.code(),
    acc::OTHER_TANGIBLE_ASSETS.code(),
    acc::INTANGIBLE_ASSETS.code(),
];
/// The current receivables under the reserve 38: 34, 36, 37 (НП(С)БО 10 п. 7).
const CURRENT_RECEIVABLES: &[&str] = &[
    acc::SHORT_TERM_BILLS_RECEIVED.code(),
    acc::CUSTOMERS.code(),
    acc::OTHER_DEBTORS_GROUP.code(),
];

/// `engine.contra_not_exceeding_base`, declared with the template Т4 `Bounded`
/// (`platform/integrity/templates/bounded.rs`): for each subconto of its base, the credit balance
/// of a contra account does not exceed the debit balance of the base under the same key (13 by
/// fixed asset, 38 by counterparty against the current receivables, `CURRENT_RECEIVABLES`). A
/// reserve kept without a counterparty (for a group of debtors) is compared with the whole
/// receivable. The balances are those at the end of the area of the check.
pub const CONTRA_NOT_EXCEEDING_BASE: Bounded = Bounded::state(
    "engine.contra_not_exceeding_base",
    "Контррахунок не більший за базовий",
    "НП(С)БО 7 п. 4 (вартість, яка амортизується); НП(С)БО 10 п. 7 (дебіторська заборгованість за чистою реалізаційною вартістю)",
    area_end,
)
.bounds(&[
    // НП(С)БО 7 п. 4: the depreciable amount is the cost less the residual value
    Bound::at_most(
        Aggregate::credit(&[acc::DEPRECIATION.code()]).by(&["fixed_asset"]),
        Aggregate::debit(DEPRECIABLE).by(&["fixed_asset"]),
    )
    .unkeyed(Unkeyed::AgainstTotal)
    .named("13", "10, 11, 12"),
    // НП(С)БО 10 п. 7, п. 8 (last paragraph), пп. 13.6: a current receivable (accounts 36 and 37)
    // is stated at its net realizable value. The reserve is kept alike for a buyer (36), for
    // another debtor (37: 377) and for the bills received (34: a current receivable that is a
    // financial asset, НП(С)БО 10 п. 7, приклад 4).
    Bound::at_most(
        Aggregate::credit(&[acc::DOUBTFUL_DEBTS_PROVISION.code()]).by(&["counterparty"]),
        Aggregate::debit(CURRENT_RECEIVABLES).by(&["counterparty"]),
    )
    .unkeyed(Unkeyed::AgainstTotal)
    .named("38", "34, 36, 37"),
])
.message(contra_message)
.cause("Контррахунок зменшує базовий рахунок і не може бути більшим за нього")
.fix("Перевірте нарахування зносу чи резерву і вибуття за карткою рахунку")
.link(contra_link)
.finish(contra_finding)
.meta(contra_meta);

fn contra_message(b: &BoundBreach<'_>) -> String {
    // saturate: a balance without a key is shown as «—»
    let (label, shown) = b.key.first().map_or((String::new(), "—".to_string()), |k| {
        let shown = if k.value.is_empty() {
            "—".to_string()
        } else {
            k.name.clone()
        };
        (k.label.clone(), shown)
    });
    format!(
        "Сальдо рахунку {} ({label}: {shown}) {} більше за сальдо рахунків {} {}",
        b.bound.name,
        crate::accounting::format::money(Amount::new(b.subject.decimal())),
        b.bound.limit_name,
        crate::accounting::format::money(Amount::new(b.limit.decimal()))
    )
}

fn contra_link(b: &BoundBreach<'_>) -> Link {
    match b.scope {
        Scope::Moment { org, area, .. } => card(org, b.bound.name, area),
        Scope::Document { doc } => Link::Document { id: doc.id },
    }
}

/// The key and details of the rule's finding: the contra account and the value of its key (`null`
/// is the pool without analytics).
fn contra_finding(f: Finding, b: &BoundBreach<'_>) -> Finding {
    let key = b
        .key
        .first()
        .map(|k| k.value.clone())
        .filter(|v| !v.is_empty());
    f.key(value(&ContraKey {
        contra: b.bound.name,
        key: key.clone(),
    }))
    .details(value(&ContraFigures {
        contra: b.bound.name,
        base: b.bound.limit.accounts(),
        key,
        contra_balance: Amount::new(b.subject.decimal()),
        base_balance: Amount::new(b.limit.decimal()),
    }))
}

fn contra_meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(
        "НП(С)БО 7 «Основні засоби»",
        "п. 4",
        2022,
        7,
        29,
    ))
    .also(Basis::verified(
        "НП(С)БО 10 «Дебіторська заборгованість»",
        "п. 7",
        2020,
        11,
        3,
    ))
    .area("balance")
    .level(Level::L3)
    .gate(Gate::Integrity)
    .outcome(Outcome::Warn)
    .since(SINCE)
    .cost(Cost::PerOrgPeriod)
}

/// The auxiliary account of the opening balances.
pub const OPENING_ACCOUNT: &str = crate::acc::OPENING_BALANCES.code();

/// `engine.opening_account_zero`.
pub struct OpeningAccountZero;

impl Invariant for OpeningAccountZero {
    fn code(&self) -> &str {
        "engine.opening_account_zero"
    }

    fn label(&self) -> &str {
        "Допоміжний рахунок 00 після введення залишків не має сальдо"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 3 абз. 1 (подвійний запис: вступний баланс збалансований); рахунку 00 в Інструкції № 291 немає — технічний рахунок введення залишків"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_996;
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Закон № 996-XIV",
                "ст. 9 ч. 3 абз. 1",
                y,
                m,
                d,
            ))
            .area("balance")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Business)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            // The legal operation: the capital line of «Введення залишків» (Дт 00 Кт 40x / 44).
            .legal_paths(&["opening_balance"])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if ctx.chart.get(OPENING_ACCOUNT).is_none() {
            return Ok(());
        }
        let net: Amount = balances_at(ctx, org, area, OPENING_ACCOUNT, 0)?
            .iter()
            .map(|r| r.net())
            .sum();
        if net.is_zero() {
            return Ok(());
        }
        // An individual entrepreneur keeps no balance sheet (Закон № 996-XIV ст. 2 does not name
        // him), so the difference of his opening balances is his own funds, entered as Кт 401 (the
        // wizard does this itself, `mod-fop` step `fop.own_funds`).
        let fop = ctx
            .read
            .catalog_item_opt(org)?
            .map(|i| crate::core_catalogs::OrgKind::of(&i))
            .transpose()?
            == Some(crate::core_catalogs::OrgKind::Fop);
        if fop {
            let money = crate::accounting::format::money;
            out.push(
                Finding::new(format!(
                    "Допоміжний рахунок 00 має сальдо {}: різницю вступних залишків не записано як власні кошти підприємця",
                    money(net)
                ))
                .key(value(&OpeningKey {
                    account: OPENING_ACCOUNT,
                }))
                .magnitude(net.decimal().abs())
                .cause("Рахунок 00 — технічний рахунок введення залишків і після нього має нульове сальдо. Для ФОП різниця між введеними залишками активів і зобов'язань — власні кошти підприємця (бухгалтерський баланс ФОП не складає)")
                .fix(if net.is_negative() {
                    format!(
                        "Додайте у «Введення залишків» рядок Кт 401 (власні кошти підприємця) на {} або виправте помилковий залишок",
                        money(-net)
                    )
                } else {
                    format!(
                        "Додайте у «Введення залишків» рядок Дт 401 (власні кошти підприємця) на {} або виправте помилковий залишок",
                        money(net)
                    )
                })
                .link(card(org, OPENING_ACCOUNT, area))
                .details(value(&OpeningFigures {
                    account: OPENING_ACCOUNT,
                    balance: net,
                })),
            );
            return Ok(());
        }
        out.push(
            Finding::new(format!(
                "Допоміжний рахунок 00 має сальдо {}: введені залишки не збалансовані",
                crate::accounting::format::money(net)
            ))
            .key(value(&OpeningKey {
                    account: OPENING_ACCOUNT,
                }))
            .magnitude(net.decimal().abs())
            .cause("Вступні залишки не збалансовано: сума дебетових залишків, введених документами «Введення залишків», не дорівнює сумі кредитових (подвійний запис, Закон № 996-XIV ст. 9 ч. 3)")
            .fix(if net.is_negative() {
                format!(
                    "Додайте у «Введення залишків» рядок капіталу Кт 40х «Зареєстрований (пайовий) капітал» або Кт 441 «Прибуток нерозподілений» на {} чи виправте помилковий залишок: місяць закриється, коли сальдо рахунку 00 стане нульовим",
                    crate::accounting::format::money(-net)
                )
            } else {
                format!(
                    "Додайте у «Введення залишків» рядок Дт 442 «Непокриті збитки» на {} (або зменшіть капітал 40х) чи виправте помилковий залишок: місяць закриється, коли сальдо рахунку 00 стане нульовим",
                    crate::accounting::format::money(net)
                )
            })
            .link(card(org, OPENING_ACCOUNT, area))
            .details(value(&OpeningFigures {
                    account: OPENING_ACCOUNT,
                    balance: net,
                })),
        );
        Ok(())
    }
}
