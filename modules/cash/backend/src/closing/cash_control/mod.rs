//! Closing step «Контроль банку і каси» (`cash.control`, order 5): runs first and only produces
//! diagnostics:
//! * unposted bank and cash documents of the month (e.g. drafts from a statement import);
//! * the rules of the module ([`crate::rules`], through the registry — one check, one rule): the
//!   cash limit of a desk at the end of a day (`cash.desk_limit`; formerly the diagnostic
//!   `cash_limit_exceeded`), the cash settlements with one counterparty above the limit of a day
//!   (`cash.settlement_limit`; formerly `cash_settlement_limit_exceeded`), the advances to an
//!   accountable person who had not reported for the previous one
//!   (`cash.accountable_report_before_next`; formerly `accountable_issued_without_report`) and the
//!   advances not covered by their deadline (`cash.accountable_overdue_is_income`, new) — warnings;
//! * accountable amounts not covered by advance reports at the end of the month (info);
//! * per-diem above the tax-free norm that payroll has to tax as an additional benefit (info);
//! * settlements under a contract whose debt and advance are not netted as the register says — the
//!   rule of the core `engine.settlements_debt_advance_split`, called through the registry (see
//!   `engine::settlements::split`, which keeps documents consistent; what remains comes from a debt
//!   and an advance left under one contract by the opening balances or a manual operation). A
//!   ledger balance that differs from the `settlements` register is the month-end rule of its
//!   mirror (`engine.register_matches_ledger_month_end`, step «Контрольні перевірки»), not a
//!   diagnostic of this step.

mod settlements_ledger;

use crate::documents::money_common::model::BankRequisites;
use engine::accountable::AccountableRecord;
use engine::format;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{RegisterRecord, TypedRow};
use engine::{Gate, RuleScope};

use settlements_ledger::settlements_ledger;

use crate::rules::notices::CashNotice;

/// Document types checked for drafts.
pub const MONEY_DOC_TYPES: &[&str] = &[
    "cash.bank_receipt",
    "cash.bank_payment",
    "cash.receipt",
    "cash.expense",
    "cash.advance_report",
    "cash.currency_purchase",
    "cash.currency_sale",
];

/// Diagnostics of one kind listed one by one; the rest is counted.
const MAX_DOC_DIAGNOSTICS: i64 = 20;

/// The step.
pub struct CashControl;

fn drafts(tx: &ReadCtx<'_>, org: &Id, period: Period, out: &mut StepOutcome) -> Result<()> {
    let page = tx.documents_page(&DocFilter {
        org: Some(*org),
        types: Some(MONEY_DOC_TYPES.iter().map(|s| s.to_string()).collect()),
        from: Some(period.first_day()),
        to: Some(period.last_day()),
        status: Some(DocStatus::Draft),
        include_deleted: Some(false),
        ascending: true,
        limit: Some(MAX_DOC_DIAGNOSTICS),
        ..Default::default()
    })?;
    let docs = page.items;
    for d in &docs {
        let title = tx
            .document_title(&d.id)?
            .unwrap_or_else(|| d.number.clone());
        out.diagnostics.push(
            Notice::new(CashNotice::DocNotPosted, format!("{title} не проведено"))
                .cause(if d.header.read(BankRequisites::F.import_key)?.is_some() {
                    "Документ створено імпортом виписки і залишено чернеткою для перевірки"
                } else {
                    "Документ збережено як чернетку"
                })
                .link(Link::Document { id: d.id })
                .into(),
        );
    }
    let shown = u64::try_from(docs.len()).map_err(|e| Error::internal(e.to_string()))?;
    // The count of a filtered list stops at «понад 10 000».
    let rest = i64::try_from(page.total.count().saturating_sub(shown))
        .map_err(|e| Error::internal(e.to_string()))?;
    let more = if page.total.is_exact() {
        ""
    } else {
        "понад "
    };
    if rest > 0 {
        out.diagnostics.push(
            Notice::new(
                CashNotice::DocsNotPostedMore,
                format!(
                    "Ще {more}{} банку і каси за {}",
                    kernel::words::counted(
                        rest,
                        [
                            "непроведений документ",
                            "непроведені документи",
                            "непроведених документів"
                        ]
                    ),
                    period.label_ua()
                ),
            )
            .into(),
        );
    }
    Ok(())
}

fn accountable(tx: &ReadCtx<'_>, org: &Id, period: Period, out: &mut StepOutcome) -> Result<()> {
    let names = tx.names();
    let rows = tx.balance(
        engine::accountable::REGISTER,
        org,
        MomentBound::end_of_day(period.last_day()),
        &DimFilter::new(),
        &[AccountableRecord::F.employee.name()],
    )?;
    for r in rows {
        let AccountableRecord { employee, amount } = AccountableRecord::from_reg_row(&r)?;
        let who = names.get(&employee.id().to_string());
        if amount.is_positive() {
            out.diagnostics.push(
                Notice::new(
                    CashNotice::AccountableOpen,
                    format!(
                        "Підзвітна особа {who}: неповернена підзвітна сума {} на кінець місяця",
                        format::money(amount)
                    ),
                )
                .cause("Видані під звіт кошти не закрито авансовим звітом або поверненням")
                .into(),
            );
        } else if amount.is_negative() {
            out.diagnostics.push(
                Notice::new(
                    CashNotice::AccountableOverspent,
                    format!(
                        "Підзвітна особа {who}: перевитрата {} не відшкодована",
                        format::money(-amount)
                    ),
                )
                .into(),
            );
        }
    }
    Ok(())
}

fn excess_per_diem(
    tx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
    out: &mut StepOutcome,
) -> Result<()> {
    for e in crate::queries::excess_per_diem(tx, org, period.first_day(), period.last_day())? {
        out.diagnostics.push(
            Notice::new(
                CashNotice::PerDiemExcess,
                format!(
                    "Авансовий звіт {} ({}): добові понад норму {} — надміру витрачені кошти на відрядження (пп. 164.2.11 ПКУ) для нарахування ПДФО і військового збору",
                    e.number,
                    e.employee_name,
                    format::money(e.amount)
                ),
            )
            .link(Link::Document { id: e.doc })
            .into(),
        );
    }
    Ok(())
}

impl ClosingStep for CashControl {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "cash.control"
    }

    fn label(&self) -> &str {
        "Контроль банку і каси"
    }

    fn order(&self) -> u32 {
        5
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let mut out = StepOutcome::default();
        {
            let read = cx.read();
            drafts(&read, org, period, &mut out)?;
            accountable(&read, org, period, &mut out)?;
            excess_per_diem(&read, org, period, &mut out)?;
        }
        // Runs the module's rules (`crate::rules`): the cash limit, the settlement limit, the
        // advances without a report and the month's overdue advances (a run of days on which one
        // desk is over its limit is one diagnostic).
        out.diagnostics
            .extend(crate::rules::desk_limit::group_step_diagnostics(
                cx.check_rules(
                    org,
                    period,
                    &RuleScope::rules(crate::rules::STEP_RULES),
                    Gate::Close,
                )?,
            ));
        settlements_ledger(cx, org, period, &mut out)?;
        if out.diagnostics.is_empty() {
            out.skipped = true;
        }
        Ok(out)
    }
}
