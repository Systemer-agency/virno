//! Settlements of a currency operating lease on the contract's account (685 for the lessee, 377 for
//! the lessor). One account keeps both the rent debt, a monetary item (НП(С)БО 21 п. 4, 7 «а»:
//! revalued at the balance date, with the difference on a settled part booked on the payment date,
//! п. 8), and the advance paid ahead of it, a non-monetary item kept at the rates of the advances
//! (п. 6, 7 «б»). The sides depend on the party: the lessee owes on the credit and has paid ahead
//! on the debit, the lessor the other way round.

use chrono::NaiveDate;
use engine::prelude::*;
use kernel::Valued;

use crate::domain::book_value::Carried;
use crate::model::contract::FinContract;
use crate::model::fin_kind::FinKind;
use crate::queries::balances::gl_net;

/// The party of an operating lease.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeaseParty {
    /// The organization rents (`LEASE_IN_OPERATING`): the rent is owed on the credit of 685.
    Lessee,
    /// The organization lets (`LEASE_OUT_OPERATING`): the rent is due on the debit of 377.
    Lessor,
}

impl LeaseParty {
    /// The party of an operating lease contract; `None` for another kind.
    pub fn of(kind: FinKind) -> Option<LeaseParty> {
        match kind {
            FinKind::LeaseInOperating => Some(LeaseParty::Lessee),
            FinKind::LeaseOutOperating => Some(LeaseParty::Lessor),
            FinKind::LoanReceived
            | FinKind::AidReceived
            | FinKind::LoanIssued
            | FinKind::AidIssued
            | FinKind::Deposit
            | FinKind::LeaseInFinance => None,
        }
    }

    /// The balance as the party sees its advance: positive is an advance (the lessee's debit, the
    /// lessor's credit), negative is the rent debt.
    fn advance_of(self, net: Carried) -> Carried {
        match self {
            LeaseParty::Lessee => net,
            LeaseParty::Lessor => net.negated(),
        }
    }
}

/// The balance of an operating lease contract's account: either an advance or a rent debt, never
/// both. Both are positive numbers; the one that does not apply is zero.
#[derive(Debug, Clone, Copy)]
pub struct LeasePosition {
    /// What was paid ahead of the rent, at the rates of the advances.
    pub advance: Carried,
    /// The rent recognized and not settled, at its book value.
    pub debt: Carried,
}

/// The contract's position on its account at `bound`. A hryvnia balance with zero currency (an
/// exchange difference not recognized yet) counts as a debt, because it is monetary.
pub fn position(
    ctx: &dyn PostingReads,
    c: &FinContract,
    party: LeaseParty,
    bound: MomentBound,
) -> Result<LeasePosition> {
    let net = party.advance_of(gl_net(ctx, c, &c.account(), bound)?);
    let zero = Carried::zero(c.currency());
    Ok(if net.owed().is_positive() {
        LeasePosition {
            advance: net,
            debt: zero,
        }
    } else {
        LeasePosition {
            advance: zero,
            debt: net.negated(),
        }
    })
}

/// The parts that paid the contract's advance up to the end of `date`, newest first: the payments
/// (and an opening balance) on the advance side (the lessee's debit, the lessor's credit), in the
/// contract currency with their hryvnias. Exchange differences (no amount in the currency) and red
/// storno are not payments.
pub fn advance_layers(
    ctx: &dyn PostingReads,
    c: &FinContract,
    party: LeaseParty,
    date: NaiveDate,
) -> Result<Vec<Valued>> {
    let chart = ctx.chart()?;
    let account = c.account();
    let subs = c.subs(&chart, &account);
    let mut sub_filter: [Option<String>; 3] = Default::default();
    for (i, s) in subs.iter().enumerate().take(3) {
        if !s.is_empty() {
            sub_filter[i] = Some(s.clone());
        }
    }
    let q = EntryQuery {
        org: Some(c.org),
        to: Some(date),
        account: Some(account.clone()),
        sub_filter: sub_filter.clone(),
        ..Default::default()
    };
    let ours = |side: &[Option<String>; 3]| {
        sub_filter
            .iter()
            .zip(side)
            .all(|(want, got)| want.is_none() || want == got)
    };
    let currency = c.currency();
    let mut layers = Vec::new();
    for e in ctx.gl_entries(&q)? {
        let g = &e.entry;
        let (acc, sub, cur) = match party {
            LeaseParty::Lessee => (&g.dr, &g.dr_sub, g.dr_cur),
            LeaseParty::Lessor => (&g.cr, &g.cr_sub, g.cr_cur),
        };
        if !chart.is_under(acc, &account) || !ours(sub) {
            continue;
        }
        let Some(cur) = cur.filter(|x| x.currency() == currency) else {
            continue;
        };
        if !cur.is_positive() || !g.amount.is_positive() {
            continue;
        }
        if let Some(v) = Valued::new(cur, g.amount) {
            layers.push(v);
        }
    }
    layers.reverse();
    Ok(layers)
}
