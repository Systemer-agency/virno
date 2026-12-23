//! `retail.z_complete`: the Z-reports of a month are complete. Two checks of every closed month of
//! the area (and of the month that a running closing is closing, since the step `retail.checks`
//! calls the rule):
//!
//! 1. **A Z-report for every day with settlement operations of a store with a PRRO**: a settlement
//!    operator creates the fiscal report receipts daily «у разі здійснення розрахункових операцій»
//!    (Закон № 265/95-ВР, ст. 3 п. 9, ред. від 26.06.2026), so a day without sales needs no
//!    Z-report. The program learns of the sales of a PRRO only from its Z-reports, so it knows of a
//!    settlement day without a Z-report only from a shift of the PRRO whose Z-report is missing:
//!    the working days strictly between two Z-reports of the store whose shift numbers skip a
//!    number are the days of the missed shifts (a provisional decision). Only days up to today
//!    count. One finding per store and month lists those days.
//! 2. **The shift numbers of the Z-reports of one PRRO have no gaps**: a working shift of a PRRO is
//!    closed by its fiscal report receipt, one Z-report per shift, and a shift is not longer than
//!    24 hours (Порядок застосування ПРРО, наказ Мінфіну від 23.06.2020 № 317; роз'яснення ДПС
//!    **(unverified** the point and whether the PRRO numbers its shifts consecutively**)**). The
//!    fiscal number of a Z-report is given by the fiscal server of the ДПС and is not consecutive,
//!    so the sequence is that of `shiftNumber` («Номер зміни»): a shift number skipped between two
//!    Z-reports of the PRRO (the latest Z-report before the month included) is a shift whose
//!    Z-report was not entered or imported. Z-reports without a shift number are not judged.
//!
//! Draft Z-reports count (their own diagnostic `retail.z_draft` stops the closing); documents
//! marked for deletion do not. Level L3, a gate of the closing, a warning (`Cl·Warn`): the offline
//! mode of a PRRO is a legal reason.

use std::collections::{BTreeMap, BTreeSet};

use engine::prelude::*;
use engine::typed::FieldSet;

use crate::documents::retail_sales_report::ZReportHeader;

/// The PRRO and the shift number of a Z-report (`("", 0)` if blank).
fn shift_of(d: &Document) -> (String, i64) {
    // saturate(body_rule): the rule reads every Z-report of the period; a damaged one is the
    // finding of `engine.body_matches_structure`, which names its field
    let h = ZReportHeader::read_draft(&d.header).value;
    (
        // saturate: a Z-report without the fiscal number is keyed under blank (posting rejects it)
        h.prro_fiscal_number.unwrap_or_default().trim().to_string(),
        // saturate: a Z-report without the shift keys under shift 0 (posting refuses it)
        h.shift_number.unwrap_or(0),
    )
}
use engine::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

use crate::documents::codes::RETAIL_SALES_REPORT;
use crate::model::catalogs::Store;

/// Code of the rule.
pub const CODE: &str = "retail.z_complete";

/// See the module documentation.
pub struct ZComplete;

/// The Z-reports of an organization dated through `to` (not marked for deletion), oldest first.
fn z_reports(ctx: &ReadCtx<'_>, org: &Id, to: Date) -> Result<Vec<Document>> {
    Ok(ctx
        .all_documents(&DocFilter {
            org: Some(*org),
            types: Some(vec![RETAIL_SALES_REPORT.to_string()]),
            to: Some(to),
            include_deleted: Some(false),
            ascending: true,
            ..Default::default()
        })?
        .into_iter()
        .filter(|d| !d.deletion_mark)
        .collect())
}

/// The working days strictly between two Z-reports of one PRRO whose shift numbers skip a number:
/// the days of the shifts whose Z-reports are missing (`zs` holds every Z-report of the store
/// through the month, in any order).
fn days_of_missed_shifts(cal: &engine::calendar::NormCalendar, zs: &[&Document]) -> BTreeSet<Date> {
    let mut by_prro: BTreeMap<String, Vec<(i64, Date)>> = BTreeMap::new();
    for d in zs {
        let (prro, number) = shift_of(d);
        if prro.is_empty() || number <= 0 {
            continue;
        }
        by_prro.entry(prro).or_default().push((number, d.date));
    }
    let mut out = BTreeSet::new();
    for (_, mut shifts) in by_prro {
        shifts.sort_unstable();
        for pair in shifts.windows(2) {
            let ((a, from), (b, to)) = (pair[0], pair[1]);
            if b <= a + 1 {
                continue;
            }
            let mut day = kernel::dates::next_day(from);
            while day < to {
                if cal.is_working_day(day) {
                    out.insert(day);
                }
                match day.succ_opt() {
                    Some(next) => day = next,
                    None => break,
                }
            }
        }
    }
    out
}

/// Check 1: the days of `period` with settlement operations of a store with a PRRO and without a
/// Z-report, that is, the working days of its missed shifts ([`days_of_missed_shifts`]), not later
/// than today. `all` holds the Z-reports of the organization through the end of the month.
fn missing_days(
    ctx: &ReadCtx<'_>,
    period: Period,
    store: &Store,
    all: &[Document],
    out: &mut Vec<Finding>,
) -> Result<()> {
    let own: Vec<&Document> = all
        .iter()
        // saturate(body_rule): the rule reads every Z-report of the period; a damaged one is the
        // finding of `engine.body_matches_structure`, which names its field
        .filter(|d| ZReportHeader::read_draft(&d.header).value.store.store == Some(store.id))
        .collect();
    let days: BTreeSet<Date> = own.iter().map(|d| d.date).collect();
    let last = period.last_day().min(ctx.today());
    let cal = engine::calendar::NormCalendar::load(ctx)?;
    let missing: Vec<Date> = days_of_missed_shifts(&cal, &own)
        .into_iter()
        .filter(|d| period.contains(*d) && *d <= last && !days.contains(d))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    let list: Vec<String> = missing.iter().map(|d| kernel::format_date_ua(*d)).collect();
    out.push(
        Finding::new(format!(
            "Магазин «{}» (ПРРО {}): немає Z-звітів за робочі дні {}",
            store.name,
            store.prro,
            list.join(", ")
        ))
        .cause("ПРРО щодня у разі здійснення розрахункових операцій формує фіскальний звітний чек (ст. 3 п. 9 Закону № 265/95-ВР); між Z-звітами цих днів пропущено номер зміни — у ці дні проводилися розрахункові операції, а Z-звіт не імпортовано")
        .fix("Імпортуйте або введіть Z-звіти за ці дні (пропущені зміни); день без розрахункових операцій Z-звіту не потребує")
        .key(json!({"check": "days", "store": store.id, "month": period}))
        .magnitude(missing.len().into())
        .at(period.last_day())
        .link(Link::Catalog {
            catalog_type: crate::model::catalogs::RETAIL_STORE.into(),
            id: store.id.id(),
        })
        .details(json!({"store": store.id, "month": period, "days": missing})),
    );
    Ok(())
}

/// One Z-report with a shift number.
struct Shift<'a> {
    number: i64,
    doc: &'a Document,
}

/// Check 2: the shift numbers skipped between the Z-reports of each PRRO dated in `period`
/// (the latest Z-report of the PRRO before the month is the first link of the chain).
fn shift_gaps(
    ctx: &ReadCtx<'_>,
    period: Period,
    zs: &[Document],
    out: &mut Vec<Finding>,
) -> Result<()> {
    let mut by_prro: BTreeMap<String, Vec<Shift<'_>>> = BTreeMap::new();
    for d in zs {
        let (prro, number) = shift_of(d);
        if prro.is_empty() || number <= 0 {
            continue;
        }
        by_prro
            .entry(prro)
            .or_default()
            .push(Shift { number, doc: d });
    }
    for (prro, mut shifts) in by_prro {
        shifts.sort_by_key(|s| (s.number, s.doc.date));
        let in_month = |s: &Shift<'_>| s.doc.date >= period.first_day();
        let Some(first) = shifts.iter().position(in_month) else {
            continue;
        };
        // The link before the month is the Z-report with the greatest shift number below the first
        // one of the month; the chain is judged from it.
        let from = first.saturating_sub(1);
        for pair in shifts[from..].windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            if !in_month(b) || b.number <= a.number + 1 {
                continue;
            }
            let skipped: Vec<String> = ((a.number + 1)..b.number).map(|n| n.to_string()).collect();
            let title = |d: &Document| -> Result<String> {
                Ok(ctx
                    .document_title(&d.id)?
                    .unwrap_or_else(|| d.number.clone()))
            };
            out.push(
                Finding::new(format!(
                    "ПРРО {prro}: між змінами № {} («{}») і № {} («{}») немає Z-звітів змін № {}",
                    a.number,
                    title(a.doc)?,
                    b.number,
                    title(b.doc)?,
                    skipped.join(", ")
                ))
                .cause("Робочу зміну ПРРО закриває фіскальний звітний чек (Z-звіт), тож кожна зміна має свій Z-звіт (Порядок застосування ПРРО, наказ Мінфіну № 317); пропущений номер зміни — Z-звіт, який не введено або не імпортовано")
                .fix("Імпортуйте або введіть Z-звіти пропущених змін; якщо номер зміни в документі вказано помилково — виправте його")
                .document(b.doc.id)
                .key(json!({"check": "shifts", "prro": prro, "from": a.number, "to": b.number}))
                .magnitude((b.number - a.number - 1).into())
                .at(b.doc.date)
                .details(json!({"prro": prro, "after": a.number, "before": b.number,
                    "skipped": skipped.len()})),
            );
        }
    }
    Ok(())
}

impl ZComplete {
    /// The findings of one month.
    fn month(ctx: &CheckCtx<'_>, org: &Id, period: Period, out: &mut Vec<Finding>) -> Result<()> {
        let read = &ctx.read;
        let stores = Store::of_org(read, org)?;
        if stores.is_empty() {
            return Ok(());
        }
        let all = z_reports(read, org, period.last_day())?;
        for store in stores.iter().filter(|s| !s.prro.is_empty()) {
            missing_days(read, period, store, &all, out)?;
        }
        shift_gaps(read, period, &all, out)
    }
}

impl Invariant for ZComplete {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "Z-звіти місяця повні: є на кожен день розрахункових операцій магазину з ПРРО, номери змін ПРРО без пропусків"
    }

    fn norm(&self) -> &str {
        "Закон № 265/95-ВР, ст. 3 п. 9 (щоденно у разі здійснення розрахункових операцій — фіскальний звітний чек); Порядок застосування програмних реєстраторів розрахункових операцій, наказ Мінфіну від 23.06.2020 № 317 (зміну закриває фіскальний звітний чек) (норму ще звіряємо)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Закон № 265/95-ВР", "ст. 3 п. 9"))
            .also(Basis::new(
                "Порядок застосування ПРРО, наказ Мінфіну № 317",
                "розд. IV (пункт ще звіряємо)",
            ))
            .area("retail")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Warn)
            .since("0.8.0")
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[RETAIL_SALES_REPORT])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for (period, _) in engine::closing::closing_months_in(ctx, org, area)? {
            Self::month(ctx, org, period, out)?;
        }
        Ok(())
    }
}
