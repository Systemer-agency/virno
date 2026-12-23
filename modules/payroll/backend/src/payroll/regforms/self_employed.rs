//! The income of self-employed suppliers (`counterparty.kind = FOP`) by month, from the ledger:
//! what the organization accrued to a ФОП for goods, works and services and what it paid. This is
//! the data of annex 4ДФ, ознака доходу 157 (наказ Мінфіну від 13.01.2015 № 4 у ред. наказу № 243,
//! розд. II п. 4 пп. 2: «у графі 3а … дохід, який нарахований фізичній особі … У разі нарахування
//! доходу його відображення у графі 3а є обов'язковим незалежно від того, виплачені такі доходи чи
//! ні»; графа 3 — «сума фактично виплаченого доходу»).
//!
//! It lives next to its only consumer, annex 4ДФ of the tax calculation ([`super::tax_calc`]). The
//! accounts are those of the core settlements service (63x, 371, the policy section
//! `settlement_accounts`, [`engine::settlements::SettlementAccounts`]), read through its public
//! API, so the payroll module knows nothing about the purchase or money documents:
//!
//! * **accrued**: Кт 631 / 632 / 685 (and the supplier accounts of the policy) with the
//!   counterparty in the subconto, against any account except money (30, 31, 33), the settlement
//!   accounts themselves (the advance offset Дт 631 Кт 371), the opening balances (00) and exchange
//!   differences (714, 945). So a receipt of goods and services counts with the VAT of a supplier
//!   that pays VAT (Дт 644 / 641 Кт 631). A debit of the same kind (a return, a correction) reduces
//!   it;
//! * **paid**: Дт 631 / 632 / 371 / 685 against the money accounts (a prepayment counts in the
//!   month it is paid, the act in its month); a refund (Дт 311 Кт 631 / 371) reduces it;
//! * **withheld**: the ПДФО and the military levy withheld from a ФОП (Дт 631 / 632 / 371 / 685 Кт
//!   641 / 642 with the item «Податок»); there is none when the ФОП gave a copy of the state
//!   registration document (п. 177.8 ПКУ, the counterparty's `fopRegistryDate` field).
//!
//! Goods bought from a ФОП count too: п. 177.8 ПКУ covers «доходи … від здійснення нею
//! підприємницької діяльності», and ознака 157 of the Довідник ознак доходів (дод. 2 Порядку № 4)
//! is «Дохід, виплачений самозайнятій особі» (unverified: ЗІР ДПС про товари, придбані у ФОП).

use std::collections::BTreeMap;

use engine::acc::{self, AnyAccount};
use engine::core_catalogs::{CounterpartyData, CounterpartyKind};
use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::settlements::SettlementAccounts;
use engine::typed::Kind;

/// Not an income: the opening balances, the exchange differences of a currency debt.
const NOT_INCOME: &[AnyAccount] = &[
    acc::OPENING_BALANCES.any(),
    acc::OPERATING_EXCHANGE_GAINS.any(),
    acc::OPERATING_EXCHANGE_LOSSES.any(),
];

/// What an organization accrued to and paid a self-employed supplier in a month.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfEmployedFlow {
    pub counterparty: Id,
    pub period: Period,
    /// Графа 3а: accrued for goods, works, services (with the VAT).
    pub accrued: Amount,
    /// Графа 3: paid (a prepayment included).
    pub paid: Amount,
    /// ПДФО withheld from the ФОП (Кт 641 «ПДФО» against his settlement accounts).
    pub pdfo: Amount,
    /// The military levy withheld (Кт 642 «Військовий збір»).
    pub military_levy: Amount,
}

/// The flows of the self-employed suppliers of `org` dated `from..=to`, by counterparty and
/// month (counterparties of kind `FOP` only; zero months left out), in the order of the
/// counterparty and the month.
pub fn self_employed_flows(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<Vec<SelfEmployedFlow>> {
    let chart = ctx.chart()?;
    let policy = ctx.policy(org, to)?;
    // The accounts the policy names (a malformed section `settlement_accounts` is the error of its
    // reader: `policy.set` refuses it, so a stored policy reads).
    let accounts = SettlementAccounts::from_policy(&policy)?;
    let (_, extra) = SettlementAccounts::policy_overrides(&policy)?;
    let mut debt: Vec<String> = vec![
        accounts.suppliers.clone(),
        accounts.suppliers_foreign.clone(),
        // Rent and other services of a ФОП are often booked to «Розрахунки з іншими кредиторами».
        acc::OTHER_CREDITORS.code().to_string(),
    ];
    let mut settlement: Vec<String> = debt.clone();
    settlement.push(accounts.advances_issued.clone());
    for a in extra {
        if !settlement.contains(&a) {
            settlement.push(a.clone());
        }
        if a != accounts.advances_issued && !debt.contains(&a) {
            debt.push(a);
        }
    }
    let under = |acc: &str, list: &[String]| list.iter().any(|g| chart.is_under(acc, g));
    let under_set =
        |acc: &str, list: &[AnyAccount]| list.iter().any(|g| chart.is_under(acc, g.code()));
    // The taxes and the accounts of their settlements from their cards.
    let pdfo_tax = engine::core_catalogs::tax_settlement(ctx, "pdfo")?;
    let levy_tax = engine::core_catalogs::tax_settlement(ctx, "military_levy")?;
    let on = |acc: &str, tax: &Option<engine::core_catalogs::TaxSettlement>| {
        tax.as_ref()
            .is_some_and(|t| chart.is_under(acc, t.account()))
    };
    let pdfo = pdfo_tax.as_ref().map(|t| t.id().to_string());
    let levy = levy_tax.as_ref().map(|t| t.id().to_string());
    let mut kinds: BTreeMap<String, bool> = BTreeMap::new();
    let mut is_fop = |cp: &str| -> Result<bool> {
        if let Some(v) = kinds.get(cp) {
            return Ok(*v);
        }
        let v = match Id::parse(cp) {
            Ok(id) => match ctx.catalog_item_opt(&id)? {
                Some(c) if c.catalog_type == Counterparty::CODE => {
                    c.data_draft::<CounterpartyData>().strict()?.kind == Some(CounterpartyKind::Fop)
                }
                _ => false,
            },
            // saturate: a subconto value that is not an id is not a counterparty card, so not a ФОП
            Err(_) => false,
        };
        kinds.insert(cp.to_string(), v);
        Ok(v)
    };
    let mut out: BTreeMap<(String, Period), SelfEmployedFlow> = BTreeMap::new();
    let mut seen: std::collections::BTreeSet<i64> = std::collections::BTreeSet::new();
    for account in &settlement {
        for e in ctx.gl_entries(&EntryQuery {
            org: Some(*org),
            from: Some(from),
            to: Some(to),
            account: Some(account.clone()),
            ..Default::default()
        })? {
            // An entry between two settlement accounts is returned once for each queried account.
            if !seen.insert(e.id) {
                continue;
            }
            let g = &e.entry;
            let period = Period::of(e.moment.date);
            for (credit, acc, subs, other, other_subs) in [
                (true, &g.cr, &g.cr_sub, &g.dr, &g.dr_sub),
                (false, &g.dr, &g.dr_sub, &g.cr, &g.cr_sub),
            ] {
                if !under(acc, &settlement) {
                    continue;
                }
                let Some(cp) = subs[0].clone().filter(|s| !s.is_empty()) else {
                    continue;
                };
                if !is_fop(&cp)? {
                    continue;
                }
                let Ok(cp_id) = Id::parse(&cp) else { continue };
                let money = under_set(other, acc::MONEY.members());
                let tax_of = || {
                    chart
                        .get(other)
                        .and_then(|a| a.subconto_index("tax"))
                        .and_then(|i| other_subs[i].clone())
                };
                let row = out
                    .entry((cp.clone(), period))
                    .or_insert_with(|| SelfEmployedFlow {
                        counterparty: cp_id,
                        period,
                        accrued: Amount::ZERO,
                        paid: Amount::ZERO,
                        pdfo: Amount::ZERO,
                        military_levy: Amount::ZERO,
                    });
                if money {
                    // Дт 63x / 371 Кт 31 is a payment; Дт 31 Кт 63x / 371 is a refund.
                    row.paid += if credit { -g.amount } else { g.amount };
                } else if !credit && on(other, &pdfo_tax) && tax_of().is_some() && tax_of() == pdfo
                {
                    row.pdfo += g.amount;
                } else if !credit && on(other, &levy_tax) && tax_of().is_some() && tax_of() == levy
                {
                    row.military_levy += g.amount;
                } else if under(acc, &debt)
                    && !under(other, &settlement)
                    && !under_set(other, NOT_INCOME)
                {
                    row.accrued += if credit { g.amount } else { -g.amount };
                }
            }
        }
    }
    Ok(out
        .into_values()
        .filter(|r| {
            !(r.accrued.is_zero()
                && r.paid.is_zero()
                && r.pdfo.is_zero()
                && r.military_levy.is_zero())
        })
        .collect())
}
