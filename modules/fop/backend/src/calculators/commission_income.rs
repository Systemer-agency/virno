//! The calculator `fop.commission_income`: the income of a principal from the sales of a commission
//! agent that no movement of money shows — the fee the agent withheld and the proceeds settled by
//! an offset ([`crate::domain::commission_income`]). It follows the settlements of the contract of
//! commission and writes the primary register of the income book `fop.income_src` on the documents
//! that settle the debt; `fop.income` books them with the rate and the limit of the year.
//! The rule follows the answer of an accounting expert.

use std::collections::HashSet;

use engine::kinds::{Contract, Counterparty};
use engine::platform::ledger::attrs::Attr;
use engine::prelude::*;
use engine::settlements::{SettlementRecord, Side};
use engine::typed::{Ref, RegisterRecord};

use crate::domain::commission_income::{By, Event, Part, commission_income};
use crate::model::policy::{CommissionWithheldIncomeDate, FopPolicy};
use crate::registers::fop_income::IncomeKind;
use crate::registers::fop_income_src::{INCOME_SRC, IncomeSrcRecord, ViolationMark};

/// Code (and `source`) of the calculator.
pub const CALC: &str = "fop.commission_income";

/// The contract of commission and the report a row comes from.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CommissionSale {
    contract: Id,
    report: Id,
}

impl Attr for CommissionSale {
    const KEY: &'static str = "commissionSale";
}

/// The calculator.
pub struct CommissionIncomeCalculator;

impl Calculator for CommissionIncomeCalculator {
    fn code(&self) -> &str {
        CALC
    }

    fn label(&self) -> Option<&str> {
        Some("Дохід від продажу через комісіонера")
    }

    fn watches(&self) -> &[&str] {
        &[SettlementRecord::CODE]
    }

    fn reads(&self) -> engine::Reads {
        engine::Reads {
            info: &["accounting_policy", engine::rule_start::RULE_START],
            // The contract is a dimension of `settlements`: its currency reads the amounts. The
            // organization kind: a legal entity has no such records.
            cards: &["contract", "organization"],
            posted_cards: &["currency"],
            ..engine::Reads::NOTHING
        }
    }

    fn writes(&self) -> Writes {
        Writes {
            registers: &[IncomeSrcRecord::CODE],
            ..Writes::NOTHING
        }
    }

    fn recalc(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[DimKey],
        from: Moment,
    ) -> Result<()> {
        let mut seen = HashSet::new();
        for key in keys {
            if let Some((agent, contract)) = customer_deal(key)?
                && seen.insert((agent, contract))
            {
                rebuild(tx, org, agent, contract, from)?;
            }
        }
        Ok(())
    }

    /// The contracts are independent: each is replayed from its own moment.
    fn recalc_keys(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[(DimKey, Moment)],
    ) -> Result<()> {
        for (key, from) in keys {
            self.recalc(tx, org, std::slice::from_ref(key), *from)?;
        }
        Ok(())
    }
}

/// The counterparty and the contract of a key of `settlements` of the side of a customer.
fn customer_deal(key: &DimKey) -> Result<Option<(Ref<Counterparty>, Ref<Contract>)>> {
    let (Some(agent), Some(contract), Some(Side::Customer)) = (
        engine::stored_id(key.dim(0), "вимір «Контрагент» регістра")?,
        engine::stored_id(key.dim(1), "вимір «Договір» регістра")?,
        key.dim(2).and_then(Side::parse),
    ) else {
        return Ok(None);
    };
    Ok(Some((Ref::new(agent), Ref::new(contract))))
}

/// The lines of the rows of one line of a settlement: more than the reports one document settles.
const PARTS_PER_LINE: i64 = 10_000;

/// The settlements of one document at one moment.
struct Step {
    at: StoredMovement,
    plus: Amount,
    plus_vat: Amount,
    minus: Amount,
}

/// Rebuilds the rows of a contract from the moment `from`.
fn rebuild(
    tx: &mut DerivedTx<'_, '_>,
    org: &Id,
    agent: Ref<Counterparty>,
    contract: Ref<Contract>,
    from: Moment,
) -> Result<()> {
    let own = MovementQuery::new(INCOME_SRC, *org)
        .filter(DimFilter::new().dim(IncomeSrcRecord::F.counterparty, &agent))
        .after(MomentBound::Before(from))
        .source(CALC);
    for m in tx.movements(&own)? {
        if m.attr::<CommissionSale>()?
            .is_some_and(|a| a.contract == contract.id())
        {
            tx.delete_movements(&m.recorder_id, Some(m.line_no))?;
        }
    }
    let income = deal_income(&tx.read(), org, agent, contract)?;
    if income.is_empty() {
        return Ok(());
    }
    let kept = former_rule_through(&tx.read(), org)?;
    for row in income {
        let date = row.at.moment.date;
        if row.at.moment < from || kept.is_some_and(|last| date <= last) {
            continue;
        }
        let record = IncomeSrcRecord {
            kind: match row.part {
                Part::Fee => IncomeKind::AgentFee,
                Part::Offset => IncomeKind::NonMonetary,
            },
            counterparty: Some(agent),
            kved: None,
            violation: match row.part {
                Part::Fee => None,
                Part::Offset => Some(ViolationMark::Yes),
            },
            amount: row.gross - row.vat,
            vat: row.vat,
        };
        let sale = CommissionSale {
            contract: contract.id(),
            report: row.report,
        };
        tx.insert_movement(
            &row.at.recorder(),
            &record.receipt().line(row.line).with(&sale),
        )?;
    }
    Ok(())
}

/// The last day whose income of a commission agent the program does not book: a database of an
/// earlier release, its periods closed or declared before the update
/// ([`crate::model::changed_rules::COMMISSION_INCOME`]).
pub fn former_rule_through(ctx: &ReadCtx<'_>, org: &Id) -> Result<Option<Date>> {
    engine::rule_start::fixed_through(ctx, org, &crate::model::changed_rules::COMMISSION_INCOME)
}

/// An income of a contract of commission that no movement of money shows.
pub struct DealIncome {
    /// The settlement that gives the income.
    pub at: StoredMovement,
    /// The line of the row on the document of the settlement.
    line: i64,
    /// The report of the agent it comes from.
    report: Id,
    pub part: Part,
    /// VAT included.
    pub gross: Amount,
    pub vat: Amount,
}

/// The income of the whole history of a contract, in time order.
pub fn deal_income(
    ctx: &ReadCtx<'_>,
    org: &Id,
    agent: Ref<Counterparty>,
    contract: Ref<Contract>,
) -> Result<Vec<DealIncome>> {
    // The answer is about an entrepreneur; the others are not read any further.
    if crate::model::status::org_kind(ctx, org)? == engine::core_catalogs::OrgKind::Legal {
        return Ok(Vec::new());
    }
    let reports = documents(ctx, org, agent, Cap::AgentSale)?;
    if reports.is_empty() {
        return Ok(Vec::new());
    }
    let offsets = documents(ctx, org, agent, Cap::DebtOffset)?;
    let steps = steps(ctx, org, agent, contract)?;
    let mut events = Vec::with_capacity(steps.len());
    for s in &steps {
        let recorder = s.at.recorder_id;
        let net = s.plus - s.minus;
        events.push(if reports.contains(&recorder) {
            Event::Report {
                proceeds: s.plus,
                vat: s.plus_vat,
                withheld: s.minus,
                fee_on_report: match FopPolicy::of(ctx, org, s.at.moment.date)?
                    .commission_withheld_income_date
                {
                    CommissionWithheldIncomeDate::ReceiptDate => false,
                    CommissionWithheldIncomeDate::ReportDate => true,
                },
            }
        } else if !net.is_negative() {
            Event::Debt(net)
        } else {
            let by = if offsets.contains(&recorder) {
                By::Offset
            } else if moves_money(ctx, &recorder)? {
                By::Money
            } else {
                By::Other
            };
            Event::Settled(-net, by)
        });
    }
    // The lines of a document: by its line of the settlement (a payment may settle several
    // contracts), then the parts one after another.
    let mut out = Vec::new();
    let mut last = None;
    let mut part = 0;
    for row in commission_income(&events) {
        let at = &steps[row.event].at;
        part = if last == Some(row.event) { part + 1 } else { 0 };
        last = Some(row.event);
        out.push(DealIncome {
            at: at.clone(),
            line: at.line_no * PARTS_PER_LINE + part,
            report: steps[row.report].at.recorder_id,
            part: row.part,
            gross: row.gross,
            vat: row.vat,
        });
    }
    Ok(out)
}

/// The contracts of commission of the organization: the agent and the contract of every report of an
/// agent dated through `to`.
pub fn deals(
    ctx: &ReadCtx<'_>,
    org: &Id,
    to: Date,
) -> Result<Vec<(Ref<Counterparty>, Ref<Contract>)>> {
    let types = ctx.app().documents_with(Cap::AgentSale);
    let mut out = Vec::new();
    if types.is_empty() {
        return Ok(out);
    }
    let currencies = ctx.currencies();
    for d in ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(types),
        to: Some(to),
        status: Some(DocStatus::Posted),
        ..Default::default()
    })? {
        for m in ctx.recorder_movements(&d.id)? {
            if m.register != SettlementRecord::CODE {
                continue;
            }
            let r = SettlementRecord::from_movement_in(&m, &currencies)?;
            if let (Some(agent), Some(contract), Side::Customer) =
                (r.counterparty, r.contract, r.side)
                && !out.contains(&(agent, contract))
            {
                out.push((agent, contract));
            }
        }
    }
    Ok(out)
}

/// The documents of a capability with the agent as their deal party, in any status: the movements
/// tell which of them are posted.
fn documents(
    ctx: &ReadCtx<'_>,
    org: &Id,
    agent: Ref<Counterparty>,
    cap: Cap,
) -> Result<HashSet<Id>> {
    let types = ctx.app().documents_with(cap);
    if types.is_empty() {
        return Ok(HashSet::new());
    }
    Ok(ctx
        .all_documents(&DocFilter {
            org: Some(*org),
            types: Some(types),
            counterparty: Some(agent.id()),
            ..Default::default()
        })?
        .into_iter()
        .map(|d| d.id)
        .collect())
}

/// Whether a document moves money (the register of the core `money_nature`).
fn moves_money(ctx: &ReadCtx<'_>, recorder: &Id) -> Result<bool> {
    Ok(ctx
        .recorder_movements(recorder)?
        .iter()
        .any(|m| m.register == engine::cash::NatureRecord::CODE))
}

/// The settlements of the contract by document, in time order.
fn steps(
    ctx: &ReadCtx<'_>,
    org: &Id,
    agent: Ref<Counterparty>,
    contract: Ref<Contract>,
) -> Result<Vec<Step>> {
    let f = SettlementRecord::F;
    let q = MovementQuery::new(SettlementRecord::CODE, *org).filter(
        DimFilter::new()
            .dim(f.counterparty, &agent)
            .dim(f.contract, &contract)
            .dim(f.side, &Side::Customer),
    );
    let mut out: Vec<Step> = Vec::new();
    for (m, r) in ctx.movements_of::<SettlementRecord>(q)? {
        let signed = if m.sign < 0 { -r.amount } else { r.amount };
        let same = out
            .last()
            .is_some_and(|s| s.at.recorder_id == m.recorder_id && s.at.moment == m.moment);
        if !same {
            out.push(Step {
                at: m,
                plus: Amount::ZERO,
                plus_vat: Amount::ZERO,
                minus: Amount::ZERO,
            });
        }
        let Some(step) = out.last_mut() else { continue };
        if signed.is_negative() {
            step.minus -= signed;
        } else {
            step.plus += signed;
            step.plus_vat += r.vat_amount;
        }
    }
    Ok(out)
}
