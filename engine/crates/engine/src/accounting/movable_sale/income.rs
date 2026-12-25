//! The 4ДФ rows for purchases of movable property from natural persons (the port «Доходи фізичних
//! осіб», [`crate::ports::PersonIncome`]; ознака доходу [`super::INCOME_CODE`]): one provider for
//! every document with [`Cap::PersonPropertyPurchase`](crate::Cap), registered by the core. There
//! is a row per purchase, «у розрізі кожного договору купівлі-продажу (міни)» (Порядок № 4 розд. II
//! п. 4 пп. 2 for the codes «104», «105»), including a first sale that is not taxed (графа 3а is
//! mandatory for accrued income; the taxes are 0).
//!
//! * **графи 3а, 4а, 5а**: the month of the purchase, with the income of the seller (the price) and
//!   the ПДФО and the military levy that the document withheld from it (the computed fields of
//!   [`super::PersonSaleFields`], the same numbers as in the entries Дт 631 Кт 641 / 642);
//! * **графи 3, 4, 5**: the month of the payment. The money paid to the seller under the contract
//!   of the purchase (Дт 631 / 632 / 371 Кт 30 / 31 / 33 with the seller and the contract in the
//!   subconto; a refund Дт 30 / 31 / 33 Кт 631 / 632 / 371 reduces it) settles the purchases of the
//!   contract in date order (FIFO). A payment of the part `p` of what is due to the seller pays the
//!   income `p × income / net` with its taxes `p × ПДФО / net` and `p × військовий збір / net` (net
//!   is the price less the taxes). The last part of a purchase takes the remainder, so the paid
//!   columns of a settled purchase equal its accrued ones. Порядок № 4 розд. II п. 4 пп. 2: графа 3
//!   — «сума фактично виплаченого доходу», графа 4 — the tax transferred with it.
//!
//! A purchase from a supplier that is not a natural person, or without the field «Майно фізичної
//! особи», has no row.

use crate::acc;
use std::collections::BTreeMap;

use kernel::{Amount, Date, Id, Period};

use super::{PersonSaleView, SaleStatement};
use crate::EntryQuery;
use crate::accounting::settlements::SettlementAccounts;
use crate::caps::Cap;
use crate::core_catalogs::CounterpartyData;
use crate::document::{DocFilter, DocStatus};
use crate::error::Result;
use crate::ports::{PersonIncome, PersonIncomeRow};
use crate::posting::PostingReads;
use crate::typed::FieldSet;

/// The money accounts (a payment, a refund).
const MONEY: &[&str] = &[
    acc::CASH.code(),
    acc::BANK_ACCOUNTS.code(),
    acc::OTHER_FUNDS.code(),
];

/// A posted purchase of movable property from a natural person with the taxes withheld.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Purchase {
    pub doc: Id,
    pub date: Date,
    pub counterparty: Id,
    pub contract: Option<Id>,
    pub income: Amount,
    pub pdfo: Amount,
    pub military_levy: Amount,
    /// What is due to the seller: the price less the taxes withheld.
    pub net: Amount,
}

/// The posted documents of `org` with [`Cap::PersonPropertyPurchase`] whose header names movable
/// property of a natural person (any date), in date order.
pub fn purchases_all(ctx: &dyn PostingReads, org: &Id) -> Result<Vec<crate::document::Document>> {
    let types = ctx.app().documents_with(Cap::PersonPropertyPurchase);
    if types.is_empty() {
        return Ok(Vec::new());
    }
    ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(types),
        status: Some(DocStatus::Posted),
        ascending: true,
        ..Default::default()
    })?
    .into_iter()
    .filter_map(|d| match SaleStatement::of_header(&d.header) {
        Ok(Some(_)) => Some(Ok(d)),
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    })
    .collect()
}

/// The posted purchases of movable property from natural persons of `org`, with the taxes computed
/// by the documents (any date), in date order.
pub fn purchases(ctx: &dyn PostingReads, org: &Id) -> Result<Vec<Purchase>> {
    let docs = purchases_all(ctx, org)?;
    let mut out = Vec::new();
    for d in docs {
        let view = PersonSaleView::read_draft(&d.header).strict()?;
        let f = view.sale;
        let Some(income) = f.seller_income.filter(|a| a.is_positive()) else {
            continue;
        };
        let Some(counterparty) = view.counterparty.map(|r| r.id()) else {
            continue;
        };
        // A purchase posted without the computed taxes gives no row: the rule
        // `engine.person_sale_tax_withheld` reports it.
        let (Some(pdfo), Some(military_levy), Some(net)) =
            (f.seller_pdfo, f.seller_military_levy, f.seller_net)
        else {
            continue;
        };
        out.push(Purchase {
            doc: d.id,
            date: d.date,
            counterparty,
            contract: view.contract.map(|r| r.id()),
            income,
            pdfo,
            military_levy,
            net,
        });
    }
    out.sort_by_key(|p| p.date);
    Ok(out)
}

/// A payment to a seller (a negative amount is a refund).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Payment {
    date: Date,
    counterparty: Id,
    contract: Option<Id>,
    amount: Amount,
}

/// The money paid to the sellers of `purchases` under their contracts up to `to` (Дт 631 / 632 / 371
/// Кт money; a refund, Дт money Кт 631 / 632 / 371, is negative), in date order.
fn payments(
    ctx: &dyn PostingReads,
    org: &Id,
    purchases: &[Purchase],
    to: Date,
) -> Result<Vec<Payment>> {
    let chart = ctx.chart()?;
    let accounts = SettlementAccounts::for_org(ctx, org, to)?;
    let settle = [
        accounts.suppliers.clone(),
        accounts.suppliers_foreign.clone(),
        accounts.advances_issued.clone(),
    ];
    let deals: std::collections::BTreeSet<(Id, Option<Id>)> = purchases
        .iter()
        .map(|p| (p.counterparty, p.contract))
        .collect();
    let mut out = Vec::new();
    for account in &settle {
        for e in ctx.gl_entries(&EntryQuery {
            org: Some(*org),
            to: Some(to),
            account: Some(account.clone()),
            ..Default::default()
        })? {
            let g = &e.entry;
            let money = |a: &str| MONEY.iter().any(|m| chart.is_under(a, m));
            let (subs, sign) = if chart.is_under(&g.dr, account) && money(&g.cr) {
                (&g.dr_sub, 1)
            } else if chart.is_under(&g.cr, account) && money(&g.dr) {
                (&g.cr_sub, -1)
            } else {
                continue;
            };
            // A blank subconto names no seller; an unreadable one is a damaged entry, never a
            // payment silently left out of the seller's income.
            let id = |i: usize, what: &str| {
                crate::stored_id(subs.get(i).and_then(Option::as_deref), what)
            };
            let Some(counterparty) = id(0, "контрагент розрахунків з продавцем рухомого майна")?
            else {
                continue;
            };
            let contract = id(1, "договір розрахунків з продавцем рухомого майна")?;
            if !deals.contains(&(counterparty, contract)) {
                continue;
            }
            out.push(Payment {
                date: e.moment.date,
                counterparty,
                contract,
                amount: if sign > 0 { g.amount } else { -g.amount },
            });
        }
    }
    out.sort_by_key(|p| p.date);
    Ok(out)
}

/// The part of a payment that settles a purchase: the income it pays and its taxes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaidPortion {
    pub doc: Id,
    pub date: Date,
    pub counterparty: Id,
    pub income: Amount,
    pub pdfo: Amount,
    pub military_levy: Amount,
}

/// Settles the purchases by the payments of their contract FIFO (see the module documentation).
fn allocate(purchases: &[Purchase], payments: &[Payment]) -> Vec<PaidPortion> {
    let mut out = Vec::new();
    // What is left to settle on each purchase: net, income, pdfo, levy.
    let mut left: Vec<(Amount, Amount, Amount, Amount)> = purchases
        .iter()
        .map(|p| (p.net, p.income, p.pdfo, p.military_levy))
        .collect();
    for pay in payments {
        let mut rest = pay.amount;
        if !rest.is_positive() {
            // A refund: not a payment of income (it returns an overpayment).
            continue;
        }
        for (i, p) in purchases.iter().enumerate() {
            if !rest.is_positive() {
                break;
            }
            if p.counterparty != pay.counterparty || p.contract != pay.contract {
                continue;
            }
            let l = &mut left[i];
            if !l.0.is_positive() {
                continue;
            }
            let net = p.net;
            let part = rest.min_of(l.0);
            let (income, pdfo, levy) = if part == l.0 {
                (l.1, l.2, l.3)
            } else {
                (
                    share(part, p.income, net),
                    share(part, p.pdfo, net),
                    share(part, p.military_levy, net),
                )
            };
            *l = (l.0 - part, l.1 - income, l.2 - pdfo, l.3 - levy);
            rest -= part;
            out.push(PaidPortion {
                doc: p.doc,
                date: pay.date,
                counterparty: p.counterparty,
                income,
                pdfo,
                military_levy: levy,
            });
        }
    }
    out
}

/// `part × x / net`, rounded to a kopeck once.
fn share(part: Amount, x: Amount, net: Amount) -> Amount {
    if net.is_zero() {
        return Amount::ZERO;
    }
    part.mul_dec(x.decimal() / net.decimal())
}

/// The portions of the payments up to `to` that settle the purchases of `org`.
pub fn paid_portions(ctx: &dyn PostingReads, org: &Id, to: Date) -> Result<Vec<PaidPortion>> {
    let all = purchases(ctx, org)?;
    let pays = payments(ctx, org, &all, to)?;
    Ok(allocate(&all, &pays))
}

/// The 4ДФ rows of `org` for `period`, a row by purchase.
pub fn rows(ctx: &dyn PostingReads, org: &Id, period: Period) -> Result<Vec<PersonIncomeRow>> {
    let all = purchases(ctx, org)?;
    let mut rows: BTreeMap<Id, PersonIncomeRow> = BTreeMap::new(); // by the document
    let rnokpp = |cp: Id| -> Result<String> {
        let card = match ctx.catalog_item_opt(&cp)? {
            Some(c) => Some(c.data_draft::<CounterpartyData>().strict()?),
            None => None,
        };
        Ok(card
            .and_then(|c| c.edrpou)
            // saturate: a seller without a РНОКПП (the card was edited after the posting) gets a
            // blank графа 2, which the calculation rejects with an error rather than filing an
            // invented code
            .unwrap_or_default())
    };
    for p in all.iter().filter(|p| period.contains(p.date)) {
        let code = rnokpp(p.counterparty)?;
        let r = row(
            &mut rows,
            p.counterparty,
            code,
            crate::typed::AnyDocRef(p.doc),
        );
        r.accrued += p.income;
        r.pdfo_accrued += p.pdfo;
        r.ml_accrued += p.military_levy;
    }
    let pays = payments(ctx, org, &all, period.last_day())?;
    for portion in allocate(&all, &pays)
        .into_iter()
        .filter(|x| period.contains(x.date))
    {
        let code = rnokpp(portion.counterparty)?;
        let r = row(
            &mut rows,
            portion.counterparty,
            code,
            crate::typed::AnyDocRef(portion.doc),
        );
        r.paid += portion.income;
        r.pdfo_paid += portion.pdfo;
        r.ml_paid += portion.military_levy;
    }
    Ok(rows.into_values().collect())
}

/// The row of a purchase, created empty.
fn row(
    rows: &mut BTreeMap<Id, PersonIncomeRow>,
    counterparty: Id,
    rnokpp: String,
    purchase: crate::typed::AnyDocRef,
) -> &mut PersonIncomeRow {
    let doc = purchase.id();
    rows.entry(doc).or_insert_with(|| PersonIncomeRow {
        counterparty,
        rnokpp,
        income_code: super::INCOME_CODE.into(),
        accrued: Amount::ZERO,
        paid: Amount::ZERO,
        pdfo_accrued: Amount::ZERO,
        pdfo_paid: Amount::ZERO,
        ml_accrued: Amount::ZERO,
        ml_paid: Amount::ZERO,
        document: Some(doc),
    })
}

/// The provider of the port: the core registers it, so both modules' purchases give one set of
/// rows.
pub struct PersonSaleIncome;

impl PersonIncome for PersonSaleIncome {
    fn rows(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        period: Period,
    ) -> Result<Vec<PersonIncomeRow>> {
        rows(ctx, org, period)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn purchase(income: i64, pdfo: i64, levy: i64) -> Purchase {
        Purchase {
            doc: Id::from_u128(1),
            date: Date::from_ymd_opt(2027, 1, 15).unwrap(),
            counterparty: Id::from_u128(7),
            contract: Some(Id::from_u128(8)),
            income: Amount::from_int(income),
            pdfo: Amount::from_int(pdfo),
            military_levy: Amount::from_int(levy),
            net: Amount::from_int(income - pdfo - levy),
        }
    }

    fn pay(day: u32, amount: i64) -> Payment {
        Payment {
            date: Date::from_ymd_opt(2027, 1, day).unwrap(),
            counterparty: Id::from_u128(7),
            contract: Some(Id::from_u128(8)),
            amount: Amount::from_int(amount),
        }
    }

    #[test]
    fn a_full_payment_pays_the_whole_income_and_taxes() {
        // 400 000 − 20 000 − 20 000 = 360 000, paid in one payment.
        let p = [purchase(400_000, 20_000, 20_000)];
        let got = allocate(&p, &[pay(20, 360_000)]);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].income, Amount::from_int(400_000));
        assert_eq!(got[0].pdfo, Amount::from_int(20_000));
        assert_eq!(got[0].military_levy, Amount::from_int(20_000));
    }

    #[test]
    fn partial_payments_sum_to_the_accrued() {
        // Of the 360 000 due, 100 000 is paid first and then 260 000; the second payment takes the
        // remainder.
        let p = [purchase(400_000, 20_000, 20_000)];
        let got = allocate(&p, &[pay(16, 100_000), pay(20, 260_000)]);
        assert_eq!(got.len(), 2);
        let income: Amount = got.iter().map(|x| x.income).sum();
        let pdfo: Amount = got.iter().map(|x| x.pdfo).sum();
        assert_eq!(income, Amount::from_int(400_000));
        assert_eq!(pdfo, Amount::from_int(20_000));
        // 100 000 × 400 000 / 360 000 = 111 111,11
        assert_eq!(got[0].income, Amount::from_scaled(11_111_111));
    }

    #[test]
    fn a_payment_under_another_contract_pays_nothing() {
        let p = [purchase(400_000, 20_000, 20_000)];
        let mut other = pay(20, 360_000);
        other.contract = Some(Id::from_u128(9));
        assert!(allocate(&p, &[other]).is_empty());
    }
}
