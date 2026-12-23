//! `inventory.costing_check` (order 30): makes the cost of the month final (a full recalculation
//! from the first open day of the month) and checks the stock: negative balances, value without
//! quantity, the module's rules for the documents of the month (`inventory.*`, `check_rules`; a
//! business rule that the commit only recorded stops the closing here), drafts of the module's
//! documents and the open results of inventory counts. Comparing the `stock` register with the
//! stock accounts is the job of the month-end rule of the mirror of `stock`
//! (`engine.register_matches_ledger_month_end`, the step «Контрольні перевірки»).

use crate::rules::notices::InventoryNotice;
use chrono::NaiveDate;
use engine::closing::StepKind;
use engine::notice::Notice;
use engine::prelude::*;
use engine::stock::register::StockRecord;
use engine::typed::Kind;
use engine::{Gate, RuleScope};

use crate::calculators::costing;
use crate::documents::{InventoryCount, MOVING_TYPES, StockSurplus, StockWriteoff};

pub struct CostingCheck;

engine::closing_step_kind!(
    /// The step «Собівартість і перевірка залишків».
    pub CostingCheckStep = "inventory.costing_check"
);

/// First open day of the period (after the lock date), `None` when the whole period is locked.
fn first_open_day(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<Option<NaiveDate>> {
    let first = period.first_day();
    Ok(match ctx.lock_date(org)? {
        Some(lock) if lock >= first => lock.succ_opt().filter(|d| *d <= period.last_day()),
        _ => Some(first),
    })
}

impl CostingCheck {
    fn any_negative_balance(tx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<bool> {
        let end = MomentBound::end_of_day(period.last_day());
        let s = StockRecord::F;
        let rows = tx.balance(
            StockRecord::CODE,
            org,
            end,
            &DimFilter::new(),
            &[s.warehouse.name(), s.item.name()],
        )?;
        // Negative balances are a matter for the prerequisites of the closing (`period_checks` of
        // `mod-closing`, `engine.negative_stock` / `engine.negative_stock_blocked`): they stop the
        // closing there unless the policy allows them, and warn there if it does. One question, one
        // function. This step only determines whether there is a negative balance, so that
        // «від'ємних залишків немає» is never reported for a month that has one. A value without
        // quantity is judged by the core rule `engine.stock_zero_qty_zero_amount` (run below with
        // the rules of the month), which answers the same question: no cost may remain without
        // quantity.
        for r in &rows {
            if r.qty(s.qty.name())?.is_negative() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn check_documents(
        tx: &ReadCtx<'_>,
        org: &Id,
        period: Period,
        out: &mut StepOutcome,
    ) -> Result<()> {
        let app = tx.app();
        let label = |t: &str| {
            app.document_meta(t)
                .map(|m| m.label.clone())
                // saturate: a document type no module registers any more shows no title
                .unwrap_or_default()
        };
        let filter = |types: &[&str], status: Option<DocStatus>| DocFilter {
            org: Some(*org),
            types: Some(types.iter().map(|t| t.to_string()).collect()),
            from: Some(period.first_day()),
            to: Some(period.last_day()),
            status,
            include_deleted: Some(false),
            ascending: true,
            ..Default::default()
        };
        let drafts = tx.all_documents(&filter(MOVING_TYPES, Some(DocStatus::Draft)))?;
        for d in drafts {
            out.diagnostics.push(
                Notice::new(
                    InventoryNotice::DocNotPosted,
                    format!("{} {} не проведено", label(&d.doc_type), d.number),
                )
                .cause("Документ збережено як чернетку, тож він не змінив залишки і собівартість")
                .link(Link::Document { id: d.id })
                .into(),
            );
        }
        let counts = tx.all_documents(&filter(&[InventoryCount::CODE], None))?;
        for c in counts {
            let lines = match crate::documents::count_lines(tx, &c) {
                Ok(l) => l,
                Err(e) => {
                    out.diagnostics.push(
                        Notice::new(
                            InventoryNotice::CountInvalid,
                            format!("Інвентаризацію {} заповнено з помилками: {e}", c.number),
                        )
                        .link(Link::Document { id: c.id })
                        .into(),
                    );
                    continue;
                }
            };
            let followers = tx.documents_based_on(&c.id)?;
            let posted = |t: &str| {
                followers
                    .iter()
                    .any(|d| d.doc_type == t && d.is_posted() && !d.deletion_mark)
            };
            // Quantities taken by regrading offsets are no longer a shortage or a surplus
            // (Положення № 879, розд. IV п. 5).
            let (short_off, over_off) =
                crate::documents::regrading_offset::offsets_of(tx, &c, None)?;
            let left = |l: &crate::documents::inventory_count::CountLine,
                        off: &std::collections::HashMap<_, Qty>| {
                // saturate: an item without an offset has none offset
                l.diff.abs() > off.get(&l.item).copied().unwrap_or(Qty::ZERO)
            };
            if lines
                .iter()
                .any(|l| l.diff.is_negative() && left(l, &short_off))
                && !posted(StockWriteoff::CODE)
            {
                out.diagnostics.push(
                    Notice::new(
                        InventoryNotice::ShortageOpen,
                        format!("Нестачі за інвентаризацією {} не списано", c.number),
                    )
                    .cause(
                        "На підставі інвентаризації немає проведеного документа «Списання товарів»",
                    )
                    .link(Link::Document { id: c.id })
                    .into(),
                );
            }
            if lines
                .iter()
                .any(|l| l.diff.is_positive() && left(l, &over_off))
                && !posted(StockSurplus::CODE)
            {
                out.diagnostics.push(
                    Notice::new(
                        InventoryNotice::SurplusOpen,
                        format!("Надлишки за інвентаризацією {} не оприбутковано", c.number),
                    )
                    .cause("На підставі інвентаризації немає проведеного документа «Оприбуткування лишків»")
                    .link(Link::Document { id: c.id })
                    .into(),
                );
            }
        }
        Ok(())
    }
}

impl ClosingStep for CostingCheck {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        CostingCheckStep::CODE
    }

    fn label(&self) -> &str {
        "Собівартість і перевірка залишків"
    }

    /// The closing screen offers «Перевірити собівартість» for the year, before the months are
    /// closed: it compares the stored cost with a freshly computed one.
    fn year_processors(&self) -> &[&str] {
        &[crate::usecases::VERIFY_COSTING]
    }

    fn order(&self) -> u32 {
        30
    }

    /// The cost of the month is final after the step (the milestone of the costing protocol a
    /// step of another module may run after).
    fn completes(&self) -> &[&str] {
        &[engine::stock::COSTING_CLOSED]
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let mut out = StepOutcome::default();
        if let Some(from) = first_open_day(&cx.read(), org, period)? {
            // Writes the rows of the calculator `inventory.costing` on the recorders of the month
            // within its scope (its registers and accounts), not as rows of the step.
            //
            // Posting a document or changing the policy or a card immediately recalculates the cost
            // it affects (through the derived calculator `inventory.costing`), and the rule
            // `inventory.costing.incremental_equals_full` checks the stored cost against a full
            // recalculation. So a cost that this step still finds stale is a defect of the program,
            // not a notice for the accountant: the step only writes the final cost of the month.
            cx.derived(engine::stock::COSTING, org, |d| {
                costing::recalculate(d, org, Moment::start_of(from))
            })?;
        }
        let negative = Self::any_negative_balance(cx, org, period)?;
        // Runs the module's rules for the documents of the month.
        out.diagnostics.extend(cx.check_rules(
            org,
            period,
            &RuleScope::area(crate::model::MODULE),
            Gate::Close,
        )?);
        Self::check_documents(cx, org, period, &mut out)?;
        if out.diagnostics.is_empty() && !negative {
            out.diagnostics.push(
                Notice::new(
                    InventoryNotice::CostingOk,
                    "Собівартість актуальна, від'ємних залишків немає",
                )
                .into(),
            );
        }
        Ok(out)
    }
}
