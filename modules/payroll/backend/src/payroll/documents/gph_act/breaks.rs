//! The pay for the annual break of a gig specialist in the act «Акт виконаних робіт»
//! (ст. 21 Закону № 1667-IX).
//!
//! Закон № 1667-IX ст. 21 ч. 4–7: a gig specialist has an annual paid break of 17 working days,
//! unless the gig contract gives more, after six months of continuous work, unless the contract
//! gives a shorter term; it is paid at the expense of the resident by the terms of the contract.
//! The pay the contract sets apart from the fee is not a fee for the works: ПДФО — 18 %
//! (п. 167.1 ПКУ), not the 5 % of пп. 170.14¹.2, the military levy — 5 %, no ЄСВ; in 4ДФ — the
//! income feature 102, the same row as the fee. The minimum contribution of the month is computed
//! of the fee alone.
//!
//! The rows are entered by the accountant: the law leaves the amount to the contract. The working
//! days are derived of the dates until the accountant changes them.

use chrono::{Datelike, NaiveDate};
use engine::explain::{Explain, Subject};
use engine::meta::derived::DeriveScope;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{DocFields, FieldSet, Ref, TableId, TypedRow};
use kernel::WorkingDays;
use kernel::trace::{Calc, Source, Val};

use crate::hr::Calendar;
use crate::payroll::calc::{AccrualRow, T_ACCRUALS};
use crate::payroll::documents::gph_act::{GPH_ACT, GphActHeader, GphActTables};
use crate::payroll::explain::taxes as rule;
use crate::payroll::model::catalogs::accrual_kind::{Kinds, kind_codes};
use crate::payroll::model::catalogs::gph_contract::{
    GPH_CONTRACT, GphContract, GphContractData, GphContractKind,
};
use crate::payroll::model::norms as keys;
use crate::payroll::rules::notices::PayrollDocNotice as N;

/// The table of the breaks of the act.
pub const BREAKS: TableId<BreakLine, GphActTables> = GphActTables::F.breaks;
/// The rule of the derived «Днів» of a row ([`derive_break_days`]).
pub(crate) const BREAK_DAYS_RULE: &str = "payroll.gigBreakDays";

/// A row of «Оплата щорічної перерви гіг-спеціаліста».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct BreakLine {
    #[field(label = "З")]
    pub date_from: NaiveDate,
    #[field(label = "По")]
    pub date_to: NaiveDate,
    #[field(
        label = "Днів",
        derived("payroll.gigBreakDays", &["dateFrom", "dateTo"]),
        hint = "Робочі дні перерви за календарем; змініть, якщо гіг-контракт рахує їх інакше"
    )]
    pub days: WorkingDays,
    #[field(
        label = "Сума",
        hint = "За умовами гіг-контракту (ч. 7 ст. 21 Закону № 1667-IX)"
    )]
    pub amount: Amount,
}

/// The working days of the row by the calendar of the date.
pub(crate) fn derive_break_days(
    ctx: &engine::ReadCtx<'_>,
    scope: &DeriveScope<'_>,
) -> Result<Option<Value>> {
    let f = BreakLine::F;
    let Some(row) = scope.row else {
        return Ok(None);
    };
    // saturate: a malformed date of a draft derives nothing; the check of the row reports it
    let (Ok(Some(from)), Ok(Some(to))) = (row.read(f.date_from), row.read(f.date_to)) else {
        return Ok(None);
    };
    if to < from {
        return Ok(None);
    }
    Ok(Some(engine::typed::FieldValue::write_value(
        &Calendar::load(ctx)?.working(from, to),
    )))
}

/// The pay for the breaks of the act.
pub(super) fn total(doc: &Document) -> Result<Amount> {
    let mut sum = Amount::ZERO;
    for r in doc.rows(BREAKS.name()) {
        sum += r.read_or_default(BreakLine::F.amount)?;
    }
    Ok(sum)
}

/// The accruals of the breaks: a row for each row with an amount, of the month the break starts in,
/// with the number of its row in the act.
pub(super) fn accruals(
    doc: &Document,
    kinds: &Kinds,
    employee: Ref<engine::kinds::Employee>,
) -> Result<Vec<(usize, AccrualRow)>> {
    let kind = kinds.by_code(kind_codes::GIG_BREAK)?;
    let mut out = Vec::new();
    for (k, r) in doc.table_draft(BREAKS).strict()?.into_iter().enumerate() {
        let (Some(from), Some(to)) = (r.date_from, r.date_to) else {
            continue;
        };
        let Some(amount) = r.amount.filter(|a| a.is_positive()) else {
            continue;
        };
        let mut row = AccrualRow::new(employee, kind.reference(), Period::of(from), amount);
        row.from = Some(from);
        row.to = Some(to);
        // saturate: a blank number of days is the error of its field when the act is posted
        row.days = r.days.map_or(0, |d| d.get());
        row.source = Some(doc.id);
        row.note = format!(
            "Оплата щорічної перерви за гіг-контрактом, акт {}",
            doc.number
        );
        out.push((k, row));
    }
    Ok(out)
}

/// The explanations of the pay for the breaks: an accrual (`rows` of [`accruals`], in the table
/// from the row `first`) is the amount entered in the act, the header field — the sum of them.
pub(super) fn explain(ex: Explain<'_>, rows: &[(usize, AccrualRow)], first: usize) {
    if !ex.is_on() || rows.is_empty() {
        return;
    }
    let entered = |c: &mut Calc, (k, row): &(usize, AccrualRow)| {
        c.amount("breakAmount", row.amount, || {
            Source::field(format!(
                "{}/{k}/{}",
                BREAKS.name(),
                BreakLine::F.amount.name()
            ))
        })
    };
    for (n, item) in rows.iter().enumerate() {
        let mut c = ex.calc();
        let v = entered(&mut c, item);
        ex.put(
            || Subject::cell(T_ACCRUALS, first + n, "amount"),
            c.finish(rule::GPH_FEE, &v),
        );
    }
    let mut c = ex.calc();
    let items: Vec<Val> = rows.iter().map(|r| entered(&mut c, r)).collect();
    let sum = match items.as_slice() {
        [only] => only.clone(),
        _ => c.sum(&items),
    };
    ex.put(
        || Subject::field(GphActHeader::F.break_pay.name()),
        c.finish(rule::GPH_FEE, &sum),
    );
}

/// The own checks of the rows: a break belongs to a gig contract, its dates are in order, within
/// the term of the contract and do not overlap, the days and the amount are entered.
pub(super) fn check(
    rows: &[BreakLineDraft],
    contract: Option<&crate::payroll::model::catalogs::gph_contract::GphContractDataDraft>,
    errors: &mut Vec<FieldError>,
) {
    let f = BreakLine::F;
    if !rows.is_empty() && contract.is_some_and(|c| c.kind != Some(GphContractKind::Gig)) {
        errors.push(FieldError::new(
            BREAKS.name(),
            "Щорічна оплачувана перерва є лише в гіг-спеціаліста (ст. 21 Закону № 1667-IX): договір акта — не гіг-контракт",
        ));
    }
    for (i, r) in rows.iter().enumerate() {
        if let (Some(from), Some(to)) = (r.date_from, r.date_to) {
            if to < from {
                errors.push(BREAKS.row_error(
                    i,
                    f.date_to,
                    "перерва закінчується раніше, ніж починається",
                ));
            } else if let Some((cf, ct)) = contract.and_then(|c| Some((c.from?, c.to?)))
                && (from < cf || to > ct)
            {
                errors.push(BREAKS.row_error(
                    i,
                    f.date_from,
                    format!(
                        "перерва має бути в межах строку договору ({}–{})",
                        kernel::format_date_ua(cf),
                        kernel::format_date_ua(ct)
                    ),
                ));
            }
            let overlaps = rows[..i].iter().any(
                |o| matches!((o.date_from, o.date_to), (Some(a), Some(b)) if a <= to && from <= b),
            );
            if overlaps {
                errors.push(BREAKS.row_error(i, f.date_from, "дні перерви повторюють інший рядок"));
            }
        }
        if r.days.is_none_or(|d| d.is_zero()) {
            errors.push(BREAKS.row_error(i, f.days, "укажіть кількість робочих днів перерви"));
        }
        if !r.amount.is_some_and(|a| a.is_positive()) {
            errors.push(BREAKS.row_error(i, f.amount, "сума має бути більшою за нуль"));
        }
    }
}

/// The control of the breaks when the act is posted: the working days of the calendar year above
/// the days of the contract (or of the law), and a break before the work it is given after. Both
/// are notices: the contract may give more days, or an earlier break, in words the card does not
/// carry.
pub(super) fn notices(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let rows = doc.table_draft(BREAKS).strict()?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let h = GphActHeader::F;
    let (Some(contract), Some(employee)) =
        (doc.header.read(h.contract)?, doc.header.read(h.employee)?)
    else {
        return Ok(Vec::new());
    };
    let Some(card) = ctx.catalog_item_opt(&contract.id())? else {
        return Ok(Vec::new());
    };
    let card = card.data_draft::<GphContractData>().strict()?;
    let f = BreakLine::F;
    let mut out = Vec::new();
    // The days of the year: this act and the other posted acts of the performer.
    let mut years: std::collections::BTreeMap<i32, (WorkingDays, usize)> =
        std::collections::BTreeMap::new();
    for (i, r) in rows.iter().enumerate() {
        if let (Some(from), Some(days)) = (r.date_from, r.days) {
            let e = years.entry(from.year()).or_insert((WorkingDays::ZERO, i));
            e.0 += days;
            e.1 = i;
        }
    }
    for other in posted_acts(ctx, doc, employee)? {
        for r in other.table_draft(BREAKS).strict()? {
            if let (Some(from), Some(days)) = (r.date_from, r.days)
                && let Some(e) = years.get_mut(&from.year())
            {
                e.0 += days;
            }
        }
    }
    for (year, (used, row)) in years {
        let allowed = match card.break_days {
            Some(d) => d,
            // A break before the law: the act says nothing of its days.
            None => match keys::GIG_BREAK_DAYS.on(ctx, doc.date)? {
                Some(d) => WorkingDays::new(i64::from(d)),
                None => continue,
            },
        };
        if used > allowed {
            out.push(Notice::on(
                N::GigBreakDaysOver,
                BREAKS.row_error(
                    row,
                    f.days,
                    format!(
                        "За {year} рік оплачено {used} робочих днів перерви, а за гіг-контрактом і ч. 4 ст. 21 Закону № 1667-IX — {allowed}. Якщо контракт дає довшу перерву, укажіть її в картці договору «Щорічна перерва, робочих днів»"
                    ),
                ),
            ));
        }
    }
    if let Some((row, from)) = rows
        .iter()
        .enumerate()
        .filter_map(|(i, r)| r.date_from.map(|d| (i, d)))
        .min_by_key(|(_, d)| *d)
        && let Some(since) = continuous_since(ctx, &doc.org, employee, contract)?
    {
        let months = match card.break_after_months {
            Some(m) => Some(m),
            None => keys::GIG_BREAK_AFTER_MONTHS.on(ctx, from)?.map(i64::from),
        };
        // saturate: a negative number of months, which the save of the contract refuses, sets no term
        if let Some(months) = months.and_then(|m| u32::try_from(m).ok())
            && let Some(right) = since.checked_add_months(chrono::Months::new(months))
            && from < right
        {
            out.push(Notice::on(
                N::GigBreakTooEarly,
                BREAKS.row_error(
                    row,
                    f.date_from,
                    format!(
                        "Перерва з {} — раніше, ніж через {months} міс. безперервної роботи за гіг-контрактом (з {}; ч. 5 ст. 21 Закону № 1667-IX). Якщо контракт передбачає коротший строк, укажіть його в картці договору «Право на перерву через, міс.»",
                        kernel::format_date_ua(from),
                        kernel::format_date_ua(since),
                    ),
                ),
            ));
        }
    }
    Ok(out)
}

/// The other posted acts of the performer.
fn posted_acts(
    ctx: &dyn PostingReads,
    doc: &Document,
    employee: Ref<engine::kinds::Employee>,
) -> Result<Vec<Document>> {
    let mut out = Vec::new();
    for d in ctx.all_documents(&DocFilter {
        org: Some(doc.org),
        types: Some(vec![GPH_ACT.into()]),
        status: Some(DocStatus::Posted),
        party: Some(employee.id()),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })? {
        if d.id != doc.id && d.header.read(GphActHeader::F.employee)? == Some(employee) {
            out.push(d);
        }
    }
    Ok(out)
}

/// The first day of the continuous work of the performer under gig contracts up to `contract`: a
/// contract that starts the day after the previous one ends (or earlier) continues it.
fn continuous_since(
    ctx: &dyn PostingReads,
    org: &Id,
    employee: Ref<engine::kinds::Employee>,
    contract: Ref<GphContract>,
) -> Result<Option<NaiveDate>> {
    let f = <GphContractData as FieldSet>::F;
    let mut terms: Vec<(NaiveDate, NaiveDate)> = Vec::new();
    let mut since = None;
    for c in ctx.catalog_items(GPH_CONTRACT, Some(org))? {
        if c.data.read(f.employee)? != Some(employee)
            || c.data.read(f.kind)? != Some(GphContractKind::Gig)
        {
            continue;
        }
        let (Some(from), Some(to)) = (c.data.read(f.from)?, c.data.read(f.to)?) else {
            continue;
        };
        if c.id == contract.id() {
            since = Some(from);
        }
        terms.push((from, to));
    }
    let Some(mut since) = since else {
        return Ok(None);
    };
    while let Some(earlier) = terms
        .iter()
        .filter(|(from, to)| *from < since && to.succ_opt().is_some_and(|next| next >= since))
        .map(|(from, _)| *from)
        .min()
    {
        since = earlier;
    }
    Ok(Some(since))
}
