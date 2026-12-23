//! The accounting rules of the service «Валюта»:
//!
//! * `engine.fx_monetary_revalued`: at the end of a closed month, every monetary balance in a
//!   foreign currency (the currency accounts of the chart that the step `fx_revaluation` revalues:
//!   money 302, 312, 314, 316, debts 362, 632, accountable persons 372, loans 50x / 60x / 61x and
//!   their interest 684…) is shown in hryvnias at the NBU rate at the end of the balance day:
//!   hryvnias = round(currency × rate, 2) per holder, counterparty and contract (НП(С)БО 21 п. 7
//!   а): «монетарні статті в іноземній валюті відображаються з використанням валютного курсу на
//!   кінець дня дати балансу»; the difference: п. 8). Advances (371, 681) are non-monetary (п. 6, 7
//!   б)) and are not currency accounts of the chart, so they are never checked; neither are the
//!   advances kept on the account of their settlements, the debit of 685 and the credit of 377
//!   ([`super::is_advance_balance`]). A month that needs re-closing is skipped (its figures are
//!   checked after it is closed again).
//! * `engine.entry_money_fx_rate`: an entry with a currency amount on a money account in a foreign
//!   currency (under 30 and 31) is in hryvnias at the NBU rate of its date (п. 5: «із застосуванням
//!   валютного курсу на початок дня, дати здійснення господарської операції»), to within a kopeck
//!   of rounding. An entry without a currency amount (the revaluation, an exchange difference) is
//!   not an operation in the currency. A cashless operation may be recorded «в сумі, визначеній в
//!   документах банку» (НП(С)БО 21 п. 5, друге речення (право — з редакції наказу № 754 від
//!   14.07.2014; наказ № 460 зняв умову про податкове й митне законодавство)), so the rule only
//!   warns: a difference is legal when the documents of the bank give it and the policy of the
//!   enterprise uses the right. The program itself always applies the first sentence (the NBU
//!   rate), and its order on the accounting policy says so. A purchase or sale of currency at the
//!   commercial rate keeps the currency account at the NBU rate and books the difference on 333 /
//!   942 / 711, which is not a finding.

use crate::acc;
use chrono::NaiveDate;
use kernel::{Amount, CurAmount, Exact, FxRate, Id, MomentBound, Rounding};

use serde_json::json;

use super::{UAH, fx_rate_on, parse_currency, revaluation_levels};
use crate::accounting::closing::invariants::closing_months_in;
use crate::accounting::format::{amount as num, money, rate as fmt_rate};
use crate::accounting::invariants::SINCE;
use crate::error::Result;
use crate::gl::AccountQuery;
use crate::platform::integrity::{
    Area, Basis, CheckCtx, Cost, DateRange, Finding, Gate, Invariant, InvariantKind, Level,
    Outcome, RecorderData, RuleMeta,
};

/// The redaction of НП(С)БО 21 the rules were checked against (наказ № 460 від 24.09.2024,
/// z1516-24; zakon.rada.gov.ua/laws/show/z0515-00, «Редакція від 05.11.2024»).
const REDACTION_21: kernel::trace::Redaction = (2024, 11, 5);

const NP21: &str = "НП(С)БО 21 «Вплив змін валютних курсів»";

/// Code of the revaluation rule.
pub const FX_MONETARY_REVALUED: &str = "engine.fx_monetary_revalued";
/// Code of the rule for the rate of a money entry.
pub const ENTRY_MONEY_FX_RATE: &str = "engine.entry_money_fx_rate";

/// The money accounts (Інструкція № 291: 30 «Готівка», 31 «Рахунки в банках»).
const MONEY: &[&str] = &[acc::CASH.code(), acc::BANK_ACCOUNTS.code()];

/// The monetary items the rule reads: money (30, 31), settlements with debtors (36, 37) and
/// creditors (50, 60, 61, 63, 68) — Інструкція № 291, НП(С)БО 21 п. 4.
const MONETARY: &[&str] = &[
    acc::CASH.code(),
    acc::BANK_ACCOUNTS.code(),
    acc::CUSTOMERS.code(),
    acc::OTHER_DEBTORS_GROUP.code(),
    acc::LONG_TERM_LOANS.code(),
    acc::SHORT_TERM_LOANS.code(),
    acc::CURRENT_PORTION_OF_LONG_TERM_DEBT.code(),
    acc::SUPPLIERS_GROUP.code(),
    acc::OTHER_SETTLEMENTS.code(),
];

pub struct FxMonetaryRevalued;

impl Invariant for FxMonetaryRevalued {
    fn code(&self) -> &str {
        FX_MONETARY_REVALUED
    }

    fn label(&self) -> &str {
        "Монетарні валютні статті переоцінено на кінець закритого місяця"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 21 п. 7 а) (монетарні статті — за курсом на кінець дня дати балансу), п. 8 (курсові різниці), п. 4 (монетарні статті)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_21;
        RuleMeta::of(self)
            .norm(Basis::verified(NP21, "п. 7 а)", y, m, d))
            .also(Basis::verified(NP21, "п. 4, 8", y, m, d))
            .also(Basis::verified(NP21, "п. 6, 7 б)", y, m, d))
            .area("closing")
            .level(Level::L3)
            // The closed months and the month that the running closing closes (`closing_months`):
            // the step «Контрольні перевірки» runs the rule after the step `fx_revaluation` has
            // revalued the month, so a balance left at another rate stops the closing (In·Bus →
            // Cl·Bus). A closed month that is changed later «needs re-closing»
            // (`engine.closed_month_is_current`) and is skipped.
            .gate(Gate::Close)
            .outcome(Outcome::Business)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .accounts(MONETARY)
            .legal_paths(&["month_closing"])
            .violation_test("engine/crates/engine/tests/it/integrity_guarantees.rs::a_currency_balance_left_at_another_rate_stops_the_closing")
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let months = closing_months_in(ctx, org, area)?;
        if months.is_empty() {
            return Ok(());
        }
        let accounts: Vec<String> = ctx
            .chart
            .all()
            .filter(|a| a.currency && !a.off_balance && ctx.chart.is_leaf(&a.code))
            .map(|a| a.code.clone())
            .collect();
        for (period, doc) in months {
            let date = period.last_day();
            let at = MomentBound::end_of_day(date);
            for account in &accounts {
                let levels = ctx
                    .chart
                    .get(account)
                    // saturate: an account the chart has not keeps the three levels of its subconto
                    .map_or(3, |a| revaluation_levels(&a.subconto));
                let q = AccountQuery::new(account).by_subconto(levels).by_currency();
                // The sums of the account by month, read once per check.
                for row in ctx.account_balance(org, &q, at)? {
                    let Some(currency) = row.currency.clone().filter(|c| c != UAH) else {
                        continue;
                    };
                    // The amount in the currency of the row (a code outside ISO 4217 has none).
                    let Some(cur) = row.cur() else {
                        continue;
                    };
                    // an advance on the account of its settlements (685 debit, 377 credit) is
                    // non-monetary (п. 6, 7 б)) and is not revalued
                    if super::is_advance_balance(&ctx.chart, account, cur) {
                        continue;
                    }
                    // Without a rate the step reports `fx_rate_missing`.
                    let Some(rate) = rate_of(ctx, &currency, date)? else {
                        continue;
                    };
                    let net = row.net();
                    let expected =
                        FxRate::convert(rate, CurAmount::new(cur.amount(), rate.currency()))?;
                    if net == expected {
                        continue;
                    }
                    let names: Vec<String> = row
                        .sub
                        .iter()
                        .flatten()
                        .filter(|s| !s.is_empty())
                        .map(|s| ctx.name(s))
                        .collect();
                    let key = if names.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", names.join("; "))
                    };
                    let difference = net - expected;
                    let mut f = Finding::new(format!(
                        "На {} залишок рахунку {account}{key} — {} {currency} оцінено в {}, а за курсом НБУ {} на кінець дня — {} (різниця {}): монетарну статтю не переоцінено",
                        kernel::format_date_ua(date),
                        num(cur.amount()),
                        money(net),
                        fmt_rate(rate.rate()),
                        money(expected),
                        money(difference),
                    ))
                    .at(date)
                    .magnitude(difference.abs().decimal())
                    .key(json!({"account": account, "sub": row.sub, "currency": currency, "month": date}))
                    .details(json!({
                        "account": account,
                        "sub": row.sub,
                        "currency": currency,
                        "curAmount": cur.amount(),
                        "rate": rate.rate(),
                        "ledgerAmount": net,
                        "expected": expected,
                        "difference": difference,
                        "date": date,
                    }))
                    .cause("Залишок у валюті після закриття місяця не дорівнює валютній сумі за курсом НБУ на кінець дня дати балансу: місяць змінено після переоцінки або переоцінку не виконано")
                    .fix("Перезакрийте місяць: крок «Переоцінка валютних залишків» доведе гривневу оцінку до курсу на кінець місяця");
                    if let Some(doc) = doc {
                        f = f.document(doc);
                    }
                    out.push(f);
                }
            }
        }
        Ok(())
    }
}

pub struct EntryMoneyFxRate;

/// The largest difference of rounding between the hryvnias of an entry and its currency at the
/// rate: one kopeck (a line converted alone and the total rounded once).
fn tolerance() -> Amount {
    Amount::from_scaled(1)
}

impl Invariant for EntryMoneyFxRate {
    fn code(&self) -> &str {
        ENTRY_MONEY_FX_RATE
    }

    fn label(&self) -> &str {
        "Валютні гроші в проводці оцінено за курсом НБУ дати операції"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 21 п. 5 (курс на початок дня дати операції; для безготівкових — може застосовуватися сума з документів банку)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_21;
        RuleMeta::of(self)
            .norm(Basis::verified(NP21, "п. 5", y, m, d))
            .also(Basis::verified(
                "Закон № 996-XIV",
                "ст. 9 ч. 3 абз. 1",
                2026,
                4,
                1,
            ))
            .area("entry")
            .level(Level::L1)
            .gate(Gate::Commit)
            // Only a warning, following the norm: a cashless operation may be recorded in the
            // amount of the bank's documents (п. 5, друге речення, a right of the enterprise).
            .outcome(Outcome::Warn)
            // «курс на початок дня» comes from the redaction of наказ № 460 (05.11.2024); before
            // it, the rate of the operation date, the same NBU rate (unverified: the earlier text).
            .effective(DateRange::from(kernel::date!(
                REDACTION_21.0,
                REDACTION_21.1,
                REDACTION_21.2
            )))
            .since(SINCE)
            .cost(Cost::PerRecorder)
            .accounts(MONEY)
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for e in &doc.entries {
            let sides = [
                (&e.entry.dr, e.entry.dr_cur, "Дт"),
                (&e.entry.cr, e.entry.cr_cur, "Кт"),
            ];
            for (account, cur, label) in sides {
                let Some(acc) = ctx.chart.get(account) else {
                    continue;
                };
                if !acc.currency || !MONEY.iter().any(|m| ctx.chart.is_under(account, m)) {
                    continue;
                }
                // An amount in a foreign currency of the side.
                let Some(cur) = cur.filter(|c| c.currency().is_foreign() && !c.is_zero()) else {
                    continue;
                };
                let currency = cur.currency().to_string();
                let date = e.moment.date;
                let Some(rate) = fx_rate_on(&ctx.read, cur.currency(), date)? else {
                    continue;
                };
                let expected = FxRate::convert(rate, cur.abs())?;
                let cur = cur.amount();
                let difference = e.entry.amount - expected;
                if difference.abs() <= tolerance() {
                    continue;
                }
                out.push(
                    Finding::new(format!(
                        "{label} {account}: {} {currency} оцінено в {}, а за курсом НБУ {} на {} — {} (різниця {})",
                        num(cur.abs()),
                        money(e.entry.amount),
                        fmt_rate(rate.rate()),
                        kernel::format_date_ua(date),
                        money(expected),
                        money(difference),
                    ))
                    .magnitude(difference.abs().decimal())
                    .key(json!({"account": account, "side": label, "currency": currency, "line": e.line_no}))
                    .details(json!({
                        "account": account,
                        "currency": currency,
                        "curAmount": cur.abs(),
                        "rate": rate.rate(),
                        "ledgerAmount": e.entry.amount,
                        "expected": expected,
                        "difference": difference,
                    }))
                    .cause("Гривнева сума валютної операції з грошима відрізняється від валютної суми за курсом НБУ дати операції")
                    .fix("Перевірте курс НБУ на дату операції або суму в гривні з документів банку (НП(С)БО 21 п. 5, друге речення (право — з редакції наказу № 754 від 14.07.2014; наказ № 460 зняв умову про податкове й митне законодавство)): різниця купівлі чи продажу валюти за комерційним курсом відображається на 333 / 942 / 711, а не в оцінці валютного рахунку"),
                );
            }
        }
        Ok(())
    }
}

/// Code of the rule «advances are not revalued».
pub const ADVANCES_NOT_REVALUED: &str = "engine.advances_not_revalued";
/// Code of the rule for the rate at the first recognition of a currency debt.
pub const FX_SETTLEMENT_FIRST_EVENT_RATE: &str = "engine.fx_settlement_first_event_rate";

/// `engine.advances_not_revalued` (a document rule of the closing): the revaluation of the month
/// (`fx_revaluation`) writes only monetary items, the currency accounts of the chart. A
/// non-currency account is never revalued; the advances 371 and 681 are such accounts (non-monetary
/// items, НП(С)БО 21 п. 7 б): «немонетарні статті … відображаються за історичним курсом»; п. 6: the
/// advance at the rate of its date). The program keeps the advances of a currency contract on 681 /
/// 371 in hryvnias (the split of `settlement_split`), so a debt account of settlements in a
/// currency (362, 632) holds only the debt; a credit of 362 or a debit of 632 left by the opening
/// balances or a manual entry is not split as the register says, and
/// `engine.settlements_debt_advance_split` reports it.
pub struct AdvancesNotRevalued;

impl Invariant for AdvancesNotRevalued {
    fn code(&self) -> &str {
        ADVANCES_NOT_REVALUED
    }

    fn label(&self) -> &str {
        "Аванси (немонетарні статті) не переоцінюються на кінець місяця"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 21 п. 6 (аванси — за курсом на дату авансу), п. 7 б) (немонетарні статті — за історичним курсом)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_21;
        RuleMeta::of(self)
            .norm(Basis::verified(NP21, "п. 7 б)", y, m, d))
            .also(Basis::verified(NP21, "п. 6", y, m, d))
            .area("closing")
            .level(Level::L2)
            .gate(Gate::Commit)
            // The step revalues the currency accounts of the chart only: a difference on another
            // account is a defect of the program (triage: 0 findings).
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerRecorder)
            .legal_paths(&["month_closing"])
            .violation_scenario("trade/a-revaluation-of-an-advance-account-is-rolled-back")
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let revaluation = super::revaluation::REVALUATION;
        // The other side of a revaluation entry is an account of income or expenses: the
        // differences 714 / 945 / 744 / 974 and, with the classes 8 and 9 of the policy, the class
        // 8 account that the core writes a loss to first (Інструкція № 291 клас 8 абз. 4–5: «Дт 84
        // Кт 632» and at once the write-off «Дт 945 Кт 84», both with the source of the step,
        // `costs::transform`). The write-off moves an expense between the classes 8 and 9 and
        // revalues nothing, and so does its transit through the technical account 899 («Дт 899 Кт
        // 84», «Дт 945 Кт 899»); they are listed so that the rule does not take the credit 84 of
        // the write-off for a revalued advance.
        const RESULT: &[&str] = &[
            acc::OPERATING_EXCHANGE_GAINS.code(),
            acc::OPERATING_EXCHANGE_LOSSES.code(),
            acc::NON_OPERATING_EXCHANGE_GAINS.code(),
            acc::NON_OPERATING_EXCHANGE_LOSSES.code(),
            acc::MATERIAL_COSTS.code(),
            acc::LABOR_COSTS.code(),
            acc::SOCIAL_CONTRIBUTIONS.code(),
            acc::AMORTIZATION.code(),
            acc::OTHER_OPERATING_COSTS.code(),
            acc::ELEMENT_COSTS_TRANSIT.code(),
        ];
        let result = |account: &str| RESULT.iter().any(|a| ctx.chart.is_under(account, a));
        for e in doc.entries.iter().filter(|e| e.source == revaluation) {
            let g = &e.entry;
            // The revalued side: the debit of a gain, the credit of a loss.
            let (account, sub) = match (result(&g.dr), result(&g.cr)) {
                (true, true) => continue,
                (false, true) => (&g.dr, &g.dr_sub),
                _ => (&g.cr, &g.cr_sub),
            };
            let date = e.moment.date;
            let monetary = ctx.chart.get(account).is_some_and(|a| a.currency);
            let advance =
                (!monetary).then(|| "рахунок не валютний (немонетарна стаття)".to_string());
            let Some(why) = advance else {
                continue;
            };
            let names: Vec<String> = sub
                .iter()
                .flatten()
                .filter(|s| !s.is_empty())
                .map(|s| ctx.name(s))
                .collect();
            out.push(
                Finding::new(format!(
                    "Переоцінка {} переоцінила рахунок {account}{}: {why} — аванси не переоцінюються (НП(С)БО 21 п. 6, 7 б)), курсова різниця {}",
                    kernel::format_date_ua(date),
                    if names.is_empty() { String::new() } else { format!(" ({})", names.join("; ")) },
                    money(g.amount),
                ))
                .document(doc.id)
                .at(date)
                .key(json!({"account": account, "sub": sub, "line": e.line_no}))
                .magnitude(g.amount.decimal())
                .details(json!({
                    "account": account,
                    "sub": sub,
                    "amount": g.amount,
                    "date": date,
                    // The entry and the step that wrote it: the closing names the step.
                    "line": e.line_no,
                    "source": e.source,
                }))
                .cause("Крок «Переоцінка валютних залишків» записав курсову різницю на немонетарну статтю (аванс): її оцінюють за історичним курсом")
                .fix("Повідомте про помилку програми (Ctrl+Shift+B)"),
            );
        }
        Ok(())
    }
}

/// `engine.fx_settlement_first_event_rate` (a document rule, template Т5 with the rate as the
/// rate): a supply under a contract in a foreign currency is recognized in hryvnias at the NBU rate
/// of its date (НП(С)БО 21 п. 5: «із застосуванням валютного курсу на початок дня, дати здійснення
/// господарської операції»), except the part covered by an advance, which keeps the hryvnias of the
/// advance (п. 6: «у разі здійснення авансових платежів … за курсом на дату здійснення авансу»).
/// The `settlements` movement of a sale or a purchase is
/// `share of the advance in hryvnias + (currency − advanced currency) × rate`, and the share of the
/// advance is proportional to its currency (several advances of one contract are one balance of the
/// register, so their hryvnias are averaged; **(unverified)** against FIFO of the advances).
/// Cashless operations may be recorded in the amount of the bank's documents (п. 5, друге речення,
/// a right of the enterprise), so the rule only warns.
pub struct FxSettlementFirstEventRate;

impl Invariant for FxSettlementFirstEventRate {
    fn code(&self) -> &str {
        FX_SETTLEMENT_FIRST_EVENT_RATE
    }

    fn label(&self) -> &str {
        "Валютну заборгованість визнано за курсом дати операції, аванс — за курсом авансу"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 21 п. 5 (первісне визнання — за курсом дати операції), п. 6 (частина, сплачена авансом, — за курсом авансу)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_21;
        RuleMeta::of(self)
            .norm(Basis::verified(NP21, "п. 5", y, m, d))
            .also(Basis::verified(NP21, "п. 6", y, m, d))
            .area("entry")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since(SINCE)
            .cost(Cost::PerRecorder)
            .registers(&[crate::accounting::settlements::REGISTER])
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        use crate::accounting::caps::{Cap, capabilities};
        use crate::accounting::settlements::{REGISTER, Side, filter};
        let supply = capabilities(&[Cap::Supply(Side::Customer), Cap::Supply(Side::Supplier)]);
        if !ctx.read.app().document_has_any(&doc.doc_type, &supply) {
            return Ok(());
        }
        for m in doc
            .movements
            .iter()
            .filter(|m| m.register == REGISTER && m.source == "primary" && m.sign > 0)
        {
            let cur = m.row.amount(S.cur_amount.name())?;
            let (Some(cp), Some(contract), Some(side)) = (
                m.row.dim(S.counterparty.name()),
                m.row.dim(S.contract.name()),
                m.row.dim(S.side.name()).and_then(Side::parse),
            ) else {
                continue;
            };
            let Ok(contract_id) = Id::parse(contract) else {
                continue;
            };
            if !cur.is_positive() || !super::contract_is_foreign(&ctx.read, &contract_id)? {
                continue;
            }
            let currency = super::contract_currency(&ctx.read, &contract_id)?;
            let date = m.moment.date;
            let Some(rate) = rate_of(ctx, &currency, date)? else {
                continue;
            };
            // The advance of the contract before the document is a negative balance.
            let before = ctx.read.balance_total(
                REGISTER,
                &doc.org,
                MomentBound::Before(m.moment),
                &filter(cp, contract, side),
            )?;
            let (adv_uah, adv_cur) = (
                (-before.amount(S.amount.name())?).max_of(Amount::ZERO),
                (-before.amount(S.cur_amount.name())?).max_of(Amount::ZERO),
            );
            let advanced_cur = adv_cur.min_of(cur);
            let advanced_uah = if !adv_cur.is_positive() {
                Amount::ZERO
            } else if advanced_cur == adv_cur {
                adv_uah
            } else {
                // `a × b / c` in this order (the digits of the rule before the types)
                (Exact::from(adv_uah) * Exact::from(advanced_cur))
                    .checked_div(Exact::from(adv_cur))
                    // saturate: no turnover to compare: zero
                    .unwrap_or(Exact::ZERO)
                    .round(Rounding::Kopeck)
            };
            let expected = advanced_uah
                + FxRate::convert(rate, CurAmount::new(cur - advanced_cur, rate.currency()))?;
            let amount = m.row.amount(S.amount.name())?;
            let difference = amount - expected;
            if difference.abs() <= tolerance() {
                continue;
            }
            out.push(
                Finding::new(format!(
                    "{} {currency} за договором «{}» визнано в {}, а за курсом НБУ {} на {}{} — {} (різниця {})",
                    num(cur),
                    ctx.name(contract),
                    money(amount),
                    fmt_rate(rate.rate()),
                    kernel::format_date_ua(date),
                    if advanced_cur.is_positive() {
                        format!(
                            " з авансом {} {currency} за курсом авансу ({})",
                            num(advanced_cur),
                            money(advanced_uah)
                        )
                    } else {
                        String::new()
                    },
                    money(expected),
                    money(difference),
                ))
                .document(doc.id)
                .at(date)
                .key(json!({"counterparty": cp, "contract": contract, "side": side.code(), "line": m.line_no}))
                .magnitude(difference.abs().decimal())
                .details(json!({
                    "currency": currency,
                    "curAmount": cur,
                    "rate": rate.rate(),
                    "advanceCur": advanced_cur,
                    "advanceUah": advanced_uah,
                    "amount": amount,
                    "expected": expected,
                    "difference": difference,
                }))
                .cause("Гривнева оцінка валютної заборгованості відрізняється від курсу НБУ дати операції (з урахуванням авансу за курсом авансу)")
                .fix("Перевірте курс НБУ на дату документа і аванси за договором"),
            );
        }
        Ok(())
    }
}
/// The dimensions and resources of `settlements`.
const S: crate::accounting::settlements::register::SettlementRecordFields =
    crate::accounting::settlements::SettlementRecord::F;

/// The NBU rate of a currency, by its code, on a date (`None` if there is no rate, or the code is
/// not in ISO 4217, for which no rate is kept).
fn rate_of(ctx: &CheckCtx<'_>, code: &str, date: NaiveDate) -> Result<Option<FxRate>> {
    match parse_currency(code) {
        Some(c) => fx_rate_on(&ctx.read, c, date),
        None => Ok(None),
    }
}
