//! «Вступні дані єдиного податку» (ВФ-): the income of the year before accounting started in the
//! program, by quarters, and the single tax and military levy of the last declaration filed before
//! the start.
//!
//! A group's limit applies to the income «протягом календарного року» (п. 291.4 ПКУ), and the
//! declaration of the 3rd group is cumulative from the start of the year (п. 294.1, 296.7 ПКУ): its
//! rows 13 and 24 (J0103509: 09 and 20) are the tax and levy accrued for the previous reporting
//! period (наказ МФУ № 578 у ред. наказу № 57). A payer who starts accounting in the program after
//! 1 January enters these figures here, from the income book kept before and from the declaration
//! filed for the last period before the start. The document is dated with the first day of
//! accounting (an open period: the wizard usually locks the day before).
//!
//! ЄСВ за себе for the months before the start: annex 1 and row 21 of a FOP's annual declaration
//! cover every month of the year in which the person was an entrepreneur (п. 296.3 ПКУ; ч. 8 ст. 9
//! Закону № 2464-VI). The table `esvMonths` holds each month's base and exemption from «Платник ЄСВ
//! за себе з» (the state registration in the year, else 1 January) to the last month before the
//! start. The program fills in the missing months with the minimum base (the minimum contribution,
//! п. 3 ч. 1 ст. 7 Закону № 2464-VI) and warns until the accountant confirms them (`esvChecked`): a
//! default of the program, not a fact.
//!
//! Posting writes nothing: the module's reads (`queries::opening`) take the year's posted document,
//! for the income book, the limit, the declaration, the closing steps of ЄП and ВЗ and the tax
//! calendar.

pub mod model;
mod texts;

use chrono::Datelike;
use engine::app::{ItemRef, Menu};
use engine::document::Phase;
use engine::notice::Notice;
use engine::prelude::*;

use crate::rules::notices::FopNotice;
use engine::typed::{DocDraft, DocInvariants, Kind, TypedRow};
use kernel::Share;

pub use model::{
    Opening, OpeningEsvLine, OpeningFixedLine, OpeningHeader, OpeningQuarterLine, OpeningTables,
    OpeningTotals, Quarter,
};

use crate::domain::esv::single_esv;
use crate::model::rates::EsvRates;
use crate::model::status::{EsvExemption, Timeline, org_kind};
use crate::model::visibility::for_single_tax;
use crate::queries::opening::{self, default_esv_from, esv_months_before, prev_period};

/// The quarters of the opening data ([`Quarter`]).
pub const QUARTERS: &[(&str, &str)] = Quarter::OPTIONS;

pub struct OpeningDoc;

/// The label of the previous reporting period of a start date; groups 1–2 file one annual
/// declaration (п. 294.1 ПКУ), they have no previous reporting period of the year.
fn prev_label(start: Date, fixed: bool) -> String {
    if fixed {
        return "немає: групи 1–2 подають річну декларацію (F0103407); ЄП і ВЗ місяців до початку обліку — у таблиці нижче".to_string();
    }
    match prev_period(start) {
        Some(p) => format!(
            "{} (остання декларація до початку обліку)",
            p.label_of(kernel::Year::of(start))
        ),
        None => {
            "немає: облік починається в I кварталі, декларацій цього року ще не подано".to_string()
        }
    }
}

impl DocumentType for OpeningDoc {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            Opening::CODE,
            "Вступні дані єдиного податку (дохід і податок з початку року)",
            "Вступні дані єдиного податку",
        )
        .total_labels(&[engine::meta::total_labels::TOTAL, ("esv", "ЄСВ")])
        .number_prefix("ВФ-")
        // The opening data of the single tax: the target of the migration and of its notices.
        .capability(engine::caps::Cap::SingleTaxOpening)
        .header_of::<OpeningHeader>()
        .tables_of::<OpeningTables>()
    }

    /// Declarations filed before accounting started are facts of the journal of submissions: the
    /// document writes them there on posting and removes them when unposted or marked for deletion.
    /// The next declaration's «Порядковий № за рік» counts them, and the grid shows their periods
    /// as «подано».
    fn after(
        &self,
        tx: &mut WriteCtx<'_>,
        doc: &Document,
        event: engine::document::Event,
    ) -> Result<()> {
        let filings = match event {
            engine::document::Event::Posted => filed_before_start(&tx.read(), doc)?,
            engine::document::Event::Created
            | engine::document::Event::Unposted
            | engine::document::Event::Deleted => Vec::new(),
        };
        let filed_on = kernel::dates::prev_day(doc.date);
        regforms::filing::set_opening(tx, &doc.org, &doc.id, &filings, filed_on)
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let fixed = fixed_at_start(ctx, doc)?;
        doc.header.write(
            OpeningHeader::F.prev_period,
            prev_label(doc.date, fixed.is_some()),
        );
        fixed_months(ctx, doc, fixed.as_ref())?;
        let total = doc
            .table_draft(OpeningTables::F.quarters)
            // saturate(input): `fill` reads a form, a card or a draft before it is saved; the
            // generic check on save reports a malformed field
            .value
            .iter()
            .fold(Amount::ZERO, |a, r| {
                // saturate: a blank field of a draft counts as zero, as in the form and in the
                // recalculation
                a + r.income.unwrap_or_default() + r.income_excess.unwrap_or_default()
            });
        doc.totals.write(OpeningTotals::F.total, total);
        esv_months(ctx, doc)
    }

    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        if let Some(first) = engine::closing::accounting_start(ctx, &doc.org)?
            && first != doc.date
        {
            out.notice(
                Notice::new(
                    FopNotice::OpeningNotOnStart,
                    format!(
                        "Дата вступних даних — перший день обліку в програмі ({}): дохід до цієї дати не повинен бути також у документах програми",
                        first.format("%d.%m.%Y")
                    ),
                )
                .at("date"),
            );
        }
        // A flag of the form: blank means not checked; a damaged one is the error of its field.
        let checked = doc.header.read_or_default(OpeningHeader::F.esv_checked)?;
        let mut defaulted = false;
        for r in esv_rows(doc).iter().filter(|_| !checked) {
            let Some((p, exempt, base)) = esv_row(r)? else {
                continue;
            };
            // A month without its norm is not warned about here; posting refuses it.
            let default = opening::esv_month_is_default(ctx, p, exempt, base);
            let Some(default) = engine::unless_refused(default)? else {
                continue;
            };
            if default {
                defaulted = true;
                break;
            }
        }
        if defaulted {
            out.notice(Notice::on(FopNotice::OpeningEsvUnchecked, FieldError::new(
                OpeningHeader::F.esv_checked.name(),
                "ЄСВ за себе за місяці до початку обліку взято типовим — мінімальна база (п. 3 ч. 1 ст. 7 Закону № 2464-VI). Звірте бази й звільнення з поданою звітністю чи карткою платника і позначте «Бази ЄСВ до початку обліку звірено»: додаток 1 і рядок 21 річної декларації охоплюють увесь рік (п. 296.3 ПКУ)",
            )));
        }
        Ok(())
    }
}

/// The status of groups 1–2 that the books start with (a FOP on the fixed single tax on the date of
/// the document); `None` for another payer.
fn fixed_at_start(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<crate::model::status::FopStatus>> {
    if !is_fop(ctx, &doc.org)? {
        return Ok(None);
    }
    Ok(Timeline::load(ctx, &doc.org)?
        .single_on(doc.date)
        .map(kernel::OnDate::into_value)
        .filter(|s| s.group.is_some_and(crate::model::status::Group::is_fixed))
        .cloned())
}

/// The month of a fixed tax row; `None` if blank, and a damaged one is the error of its field.
fn fixed_period(r: &Row) -> Result<Option<Period>> {
    r.read(OpeningFixedLine::F.period)
}

/// The months of groups 1–2 before the start and the default of «На єдиному податку з»:
/// `(the first day of the first month of the table, the default of the field)`.
///
/// A FOP of groups 1–2 registered in the year of the start is a single tax payer «з першого числа
/// місяця, наступного за місяцем, у якому відбулася державна реєстрація» (пп. 298.1.2 абз. 1 ПКУ),
/// which is the field's default. Its military levy starts with the month of registration (пп. 1.15
/// п. 16¹ підрозд. 10 розд. XX ПКУ), so the table starts with that month when the single tax starts
/// right after it (the field blank or holding exactly that date). Any other date the accountant
/// entered (a transition from the general system later in the year, пп. 298.1.4) starts the table
/// itself; without a registration in the year, it starts on 1 January.
fn fixed_from(
    entered: Option<Date>,
    registration: Option<Date>,
    start: Date,
) -> (Date, Option<Date>) {
    let jan1 = kernel::dates::first_day_of_year(start);
    let Some(r) = registration.filter(|d| d.year() == start.year()) else {
        let from = match entered {
            Some(d) => d,
            None => jan1,
        };
        return (from, Some(jan1));
    };
    let next = kernel::dates::next_day(kernel::dates::last_day_of_month(r));
    let default = (next.year() == start.year()).then_some(next);
    match entered {
        Some(d) if d != next => (d, default),
        _ => (kernel::dates::first_day_of_month(r), default),
    }
}

/// The months of groups 1–2 before the start, to the last month before it. They begin with the
/// first month of the table ([`fixed_from`]: «На єдиному податку з», or 1 January when it is blank
/// and the payer was not registered in this year). A missing month gets the rate of the status that
/// the books start with and the levy of its year (10 % of the minimum wage on 1 January, пп. 1.11
/// п. 16¹ підрозд. 10 розд. XX ПКУ). The rows that the accountant keeps stay (for a month of the
/// holiday of п. 295.5 ПКУ, 0). Another payer has no rows.
fn fixed_months(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
    fixed: Option<&crate::model::status::FopStatus>,
) -> Result<()> {
    let table = OpeningTables::F.fixed_months.name().to_string();
    let Some(status) = fixed else {
        doc.tables.insert(table, Vec::new());
        return Ok(());
    };
    let start = doc.date;
    let registered = status
        .registration_date
        .filter(|d| d.year() == start.year());
    let entered = doc
        .header
        .read(OpeningHeader::F.single_from)?
        .filter(|d| d.year() == start.year());
    let (from, default) = fixed_from(entered, status.registration_date, start);
    if entered.is_none()
        && let Some(d) = default
    {
        doc.header.write(OpeningHeader::F.single_from, d);
    }
    let months = esv_months_before(from, start);
    let line = OpeningFixedLine::F;
    // The rows with their months, read once (a damaged month is the error of the field).
    let mut rows: Vec<(Option<Period>, Row)> = Vec::new();
    for r in crate::documents::stored_rows(doc, OpeningTables::F.fixed_months) {
        let p = fixed_period(r)?;
        if p.is_some_and(|p| months.contains(&p)) {
            rows.push((p, r.clone()));
        }
    }
    for p in &months {
        if !rows.iter().any(|(q, _)| *q == Some(*p)) {
            let levy =
                crate::model::rates::YearRates::load(ctx, p.year_of())?.military_levy_monthly;
            let mut r = Row::new();
            r.write(line.period, *p);
            // п. 294.4 ПКУ: the first tax period of groups 1–2 is the month following the state
            // registration, so the registration month has no single tax (its levy is still accrued,
            // пп. 1.15 п. 16¹ підрозд. 10 розд. XX ПКУ).
            let first_period = registered.is_some_and(|d| Period::of(d) == *p);
            r.write(
                line.month_single_tax,
                if first_period {
                    Amount::ZERO
                } else {
                    status.fixed_rate
                },
            );
            r.write(line.month_military_levy, levy);
            rows.push((Some(*p), r));
        }
    }
    rows.sort_by_key(|(p, _)| *p);
    doc.tables
        .insert(table, rows.into_iter().map(|(_, r)| r).collect());
    Ok(())
}

/// Whether the payer pays ЄСВ за себе (a FOP, not a legal entity on the single tax).
fn is_fop(ctx: &dyn engine::BoundedReads, org: &Id) -> Result<bool> {
    Ok(org_kind(ctx, org)? != engine::core_catalogs::OrgKind::Legal)
}

/// The stored rows of ЄСВ of the months before the start.
fn esv_rows(doc: &Document) -> &[Row] {
    crate::documents::stored_rows(doc, OpeningTables::F.esv_months)
}

/// Whether ЄСВ is due for a month (no exemption; a blank one is due, and a damaged one is the error
/// of its field).
fn is_due(r: &Row) -> Result<bool> {
    Ok(!EsvExemption::exempts(r.read(OpeningEsvLine::F.exempt)?))
}

/// The month of an ЄСВ row; `None` if blank, and a damaged one is the error of its field.
fn period_of(r: &Row) -> Result<Option<Period>> {
    r.read(OpeningEsvLine::F.period)
}

/// Whether an ЄСВ row is as the program fills it: the month's minimum base and no exemption. An
/// exempt month is never a default row, so the norm of its year is not read.
fn default_row(ctx: &dyn engine::BoundedReads, r: &Row) -> Result<bool> {
    let Some((p, exempt, base)) = esv_row(r)? else {
        return Ok(false);
    };
    opening::esv_month_is_default(ctx, p, exempt, base)
}

/// The month, exemption and base of an ЄСВ row; `None` for a row without a month. A blank base in a
/// draft is zero, as the form and the recalculation show it; a damaged value is the error of its
/// field.
fn esv_row(r: &Row) -> Result<Option<(Period, Option<EsvExemption>, Amount)>> {
    let Some(p) = period_of(r)? else {
        return Ok(None);
    };
    Ok(Some((
        p,
        r.read(OpeningEsvLine::F.exempt)?,
        r.read_or_default(OpeningEsvLine::F.base)?,
    )))
}

/// The months of ЄСВ за себе before the start. A blank «Платник ЄСВ за себе з» is taken from the
/// statuses; a missing month gets the minimum base; a month outside the range is dropped while it
/// keeps the default values. Every month gets its contribution (22 % of the base, not less than the
/// minimum contribution, п. 3 ч. 1 ст. 7 Закону № 2464-VI; 0 for an exempt month).
fn esv_months(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<()> {
    let start = doc.date;
    let table = OpeningTables::F.esv_months.name().to_string();
    let line = OpeningEsvLine::F;
    if !is_fop(ctx, &doc.org)? {
        doc.tables.insert(table, Vec::new());
        return Ok(());
    }
    let from = match doc.header.read(OpeningHeader::F.esv_from)? {
        Some(d) => d,
        None => {
            let d = default_esv_from(&Timeline::load(ctx, &doc.org)?, start);
            doc.header.write(OpeningHeader::F.esv_from, d);
            d
        }
    };
    let months = esv_months_before(from, start);
    // The rows with their months, read once (a damaged month is the error of the field).
    let mut rows: Vec<(Option<Period>, Row)> = Vec::new();
    for r in esv_rows(doc) {
        let p = period_of(r)?;
        let inside = p.is_some_and(|p| months.contains(&p));
        if !inside && default_row(ctx, r)? {
            continue;
        }
        rows.push((p, r.clone()));
    }
    for p in &months {
        if !rows.iter().any(|(q, _)| *q == Some(*p)) {
            let mut r = Row::new();
            r.write(line.period, *p);
            r.write(line.base, EsvRates::load(ctx, *p)?.min_base());
            r.write(line.exempt, EsvExemption::NotExempt);
            rows.push((Some(*p), r));
        }
    }
    rows.sort_by_key(|(p, _)| *p);
    let mut total = Amount::ZERO;
    for (p, r) in rows.iter_mut() {
        let Some(p) = *p else {
            continue;
        };
        let esv = if is_due(r)? {
            let rates = EsvRates::load(ctx, p)?;
            single_esv(
                // saturate: a blank field of a draft counts as zero, as in the form and in the
                // recalculation
                Some(r.read(line.base)?.unwrap_or_default()),
                Share::WHOLE,
                &rates,
            )
            .1
        } else {
            Amount::ZERO
        };
        r.write(line.esv, esv);
        total += esv;
    }
    doc.tables
        .insert(table, rows.into_iter().map(|(_, r)| r).collect());
    doc.totals.write(OpeningTotals::F.esv, total);
    Ok(())
}

/// Errors in the months of ЄСВ: a month before «Платник ЄСВ за себе з» or not before the start, a
/// repeated month, a base outside the minimum wage … 20 minimum wages (ч. 1 ст. 7 Закону
/// № 2464-VI).
fn esv_errors(
    ctx: &dyn engine::BoundedReads,
    doc: &DocDraft<Opening>,
    e: &mut Vec<FieldError>,
) -> Result<()> {
    let table = OpeningTables::F.esv_months;
    let line = OpeningEsvLine::F;
    let rows = &doc.tables.esv_months;
    if rows.is_empty() {
        return Ok(());
    }
    if !is_fop(ctx, &doc.doc.org)? {
        e.push(FieldError::new(
            table.name(),
            "Юридична особа не сплачує ЄСВ за себе: таблиця ЄСВ лише для ФОП",
        ));
        return Ok(());
    }
    let start = doc.doc.date;
    let from = doc
        .header
        .esv_from
        // saturate: a blank date means 1 January
        .unwrap_or_else(|| kernel::dates::first_day_of_year(start));
    if from.year() != start.year() {
        e.push(FieldError::new(
            OpeningHeader::F.esv_from.name(),
            format!(
                "Дата має бути в {} році: зареєстрований раніше ФОП — платник ЄСВ за себе з 1 січня",
                start.year()
            ),
        ));
    }
    let months = esv_months_before(from, start);
    let mut seen = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let Some(p) = r.period else {
            continue;
        };
        if !months.contains(&p) {
            e.push(FieldError::new(
                format!("{}[{i}].{}", table.name(), line.period.name()),
                format!(
                    "{}: ЄСВ за себе до початку обліку вводиться за місяці з {} до {} (місяць початку обліку рахує програма)",
                    p.label_ua(),
                    Period::of(from).label_ua(),
                    start.format("%d.%m.%Y")
                ),
            ));
        }
        if seen.contains(&p) {
            e.push(FieldError::new(
                format!("{}[{i}].{}", table.name(), line.period.name()),
                "Місяць уже є в таблиці",
            ));
        }
        seen.push(p);
        if EsvExemption::exempts(r.exempt) {
            continue;
        }
        // saturate: a blank field of a draft is zero here; the check reports the blank field itself
        let base = r.base.unwrap_or_default();
        let rates = EsvRates::load(ctx, p)?;
        if base < rates.min_base() || base > rates.max_base {
            e.push(FieldError::new(
                format!("{}[{i}].{}", table.name(), line.base.name()),
                format!(
                    "База ЄСВ за {} має бути від {} до {} грн — від мінімальної заробітної плати до 20 її розмірів (ч. 1 ст. 7 Закону № 2464-VI); місяць без внеску позначте звільненням",
                    p.label_ua(),
                    kernel::format_amount_ua(rates.min_base()),
                    kernel::format_amount_ua(rates.max_base)
                ),
            ));
        }
    }
    Ok(())
}

/// The declarations of the year filed before the start `doc.date` (п. 294.1, 296.3 ПКУ): every
/// cumulative period from the I quarter to the last one that ended before the start
/// ([`prev_period`]). The opening data of the single tax are those of a payer of the single tax in
/// the year before the start: a legal entity files J0103509 each quarter; a ФОП of the 3rd group
/// (its group at the start, because a database begun mid-year has no status before it) files
/// F0103309; a ФОП of groups 1–2 files only the annual declaration, so none in the year before the
/// start. The opening data do not tell a «звітна нова» or a clarifying declaration before the
/// start: each period counts once (unverified: the ДПС position on HNY with clarifying
/// declarations).
fn filed_before_start(
    ctx: &ReadCtx<'_>,
    doc: &Document,
) -> Result<Vec<regforms::filing::OpeningFiling>> {
    use crate::documents::fop_declaration::DeclForm;
    use crate::domain::decl_period::DeclPeriod;
    let Some(last) = prev_period(doc.date) else {
        return Ok(Vec::new());
    };
    let form = if org_kind(ctx, &doc.org)? == engine::core_catalogs::OrgKind::Legal {
        DeclForm::J0103509
    } else if Timeline::load(ctx, &doc.org)?
        .on(doc.date)
        .is_some_and(|s| s.value().group == Some(crate::model::status::Group::G3))
    {
        DeclForm::F0103309
    } else {
        return Ok(Vec::new());
    };
    let year = kernel::Year::of(doc.date);
    Ok([DeclPeriod::Q1, DeclPeriod::H1, DeclPeriod::M9]
        .into_iter()
        .filter(|dp| *dp <= last)
        .filter_map(|dp| dp.tax_period(year))
        .map(|p| regforms::filing::OpeningFiling {
            form: form.code().to_string(),
            period: regforms::ReportPeriod::from(p),
            state: regforms::DocState::Original,
        })
        .collect())
}

/// Errors in the fixed tax of groups 1–2: rows 12 / 23 of the quarterly declaration are not theirs,
/// and each month of the table is of the year before the start, appears once and has non-negative
/// amounts.
fn fixed_errors(
    ctx: &dyn engine::BoundedReads,
    doc: &DocDraft<Opening>,
    e: &mut Vec<FieldError>,
) -> Result<()> {
    let start = doc.doc.date;
    let fixed = is_fop(ctx, &doc.doc.org)?
        && Timeline::load(ctx, &doc.doc.org)?
            .single_on(start)
            .is_some_and(|s| {
                s.value()
                    .group
                    .is_some_and(crate::model::status::Group::is_fixed)
            });
    let h = &doc.header;
    let f = OpeningHeader::F;
    if fixed {
        for (name, v) in [
            (f.single_tax.name(), h.single_tax),
            (f.military_levy.name(), h.military_levy),
        ] {
            // saturate: a blank amount is 0 (the form shows 0,00)
            if !v.unwrap_or_default().is_zero() {
                e.push(FieldError::new(
                    name,
                    "Групи 1–2 подають річну декларацію: ЄП і ВЗ кожного місяця до початку обліку вводяться в таблиці «ЄП і ВЗ груп 1–2 за місяці до початку обліку»",
                ));
            }
        }
    }
    // The tax and levy of the starting quarter accrued before the start: only for the 3rd group and
    // a legal entity, and only when accounting starts inside a quarter.
    let first_of_quarter = Period::of(start).quarter_start().first_day() == start;
    for (name, v) in [
        (
            f.start_quarter_single_tax.name(),
            h.start_quarter_single_tax,
        ),
        (
            f.start_quarter_military_levy.name(),
            h.start_quarter_military_levy,
        ),
    ] {
        // saturate: a blank amount is 0 (the form shows 0,00)
        let v = v.unwrap_or_default();
        if v.is_negative() {
            e.push(FieldError::new(name, "Сума не може бути від'ємною"));
        } else if !v.is_zero() && fixed {
            e.push(FieldError::new(
                name,
                "Групи 1–2 вводять ЄП і ВЗ кожного місяця в таблиці «ЄП і ВЗ груп 1–2 за місяці до початку обліку»",
            ));
        } else if !v.is_zero() && first_of_quarter {
            e.push(FieldError::new(
                name,
                "Облік починається з першого дня кварталу: місяців цього кварталу до початку обліку немає",
            ));
        }
    }
    let table = OpeningTables::F.fixed_months;
    let line = OpeningFixedLine::F;
    let rows = &doc.tables.fixed_months;
    if !fixed && !rows.is_empty() {
        e.push(FieldError::new(
            table.name(),
            "ЄП і ВЗ за місяці вводять лише платники груп 1–2",
        ));
        return Ok(());
    }
    if let Some(from) = h.single_from
        && from.year() != start.year()
    {
        e.push(FieldError::new(
            f.single_from.name(),
            format!(
                "Дата має бути в {} році: платник єдиного податку з попередніх років — з 1 січня",
                start.year()
            ),
        ));
    }
    let registration = fixed_at_start(ctx, &doc.doc)?.and_then(|s| s.registration_date);
    // пп. 298.1.2 абз. 1 ПКУ: ФОП груп 1–2, зареєстрований у році початку обліку, — платник ЄП з
    // першого числа місяця, наступного за місяцем державної реєстрації; раніше — помилка, місяць
    // реєстрації ЄП не має (п. 294.4), лише ВЗ (пп. 1.15 п. 16¹ підрозд. 10 розд. XX)
    let first_single = registration
        .filter(|d| d.year() == start.year())
        .map(|d| kernel::dates::next_day(kernel::dates::last_day_of_month(d)));
    if let Some(from) = h.single_from.filter(|d| d.year() == start.year())
        && fixed
        && let Some(first) = first_single
        && from < first
    {
        e.push(FieldError::new(
            f.single_from.name(),
            format!(
                "Платник єдиного податку груп 1–2 — з першого числа місяця, наступного за місяцем державної реєстрації (ПКУ пп. 298.1.2 абз. 1): {}",
                first.format("%d.%m.%Y")
            ),
        ));
    } else if let Some(from) = h.single_from.filter(|d| d.year() == start.year())
        && fixed
        && from.day() != 1
    {
        // Under пп. 298.1.4 ПКУ a transition starts on the first day of a quarter; the check
        // requires only the first day of a month.
        e.push(FieldError::new(
            f.single_from.name(),
            format!(
                "Платник єдиного податку груп 1–2 — з першого числа місяця (ПКУ пп. 298.1.2, 298.1.4): {}",
                kernel::dates::first_day_of_month(from).format("%d.%m.%Y")
            ),
        ));
    }
    let (from, _) = fixed_from(
        h.single_from.filter(|d| d.year() == start.year()),
        registration,
        start,
    );
    let months = esv_months_before(from, start);
    let mut seen = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let Some(p) = r.period else {
            continue;
        };
        if !months.contains(&p) {
            e.push(FieldError::new(
                format!("{}[{i}].{}", table.name(), line.period.name()),
                format!(
                    "{}: ЄП і ВЗ до початку обліку вводяться за місяці з {} до {}",
                    p.label_ua(),
                    Period::of(from).label_ua(),
                    start.format("%d.%m.%Y")
                ),
            ));
        }
        if seen.contains(&p) {
            e.push(FieldError::new(
                format!("{}[{i}].{}", table.name(), line.period.name()),
                "Місяць уже є в таблиці",
            ));
        }
        seen.push(p);
        for (name, v) in [
            (line.month_single_tax.name(), r.month_single_tax),
            (line.month_military_levy.name(), r.month_military_levy),
        ] {
            if v.is_some_and(|v| v.is_negative()) {
                e.push(FieldError::new(
                    format!("{}[{i}].{name}", table.name()),
                    "Сума не може бути від'ємною",
                ));
            }
        }
    }
    Ok(())
}

/// The structural invariants of «Вступні дані єдиного податку» (`engine::typed::DocInvariants`):
/// the start of accounting, the quarters before it, the tax and levy of the last declaration, the
/// months of ЄСВ за себе, one document a year. The pipeline runs them on posting with the generic
/// checks, all errors at once (1001).
impl DocInvariants for Opening {
    type Reading = DocDraft<Opening>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        e: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let start = doc.doc.date;
        if start.month() == 1 && start.day() == 1 {
            e.push(FieldError::new(
                "date",
                "Облік починається з 1 січня: доходу й податку до початку обліку цього року немає, вступні дані не потрібні",
            ));
        }
        // The quarter of the day before the start is the last one with income before it.
        let last_q = start
            .pred_opt()
            .filter(|d| d.year() == start.year())
            // saturate: no start of the books: no quarter before it
            .map_or(0, |d| (d.month() - 1) / 3 + 1);
        let quarters = OpeningTables::F.quarters.name();
        let line = OpeningQuarterLine::F;
        let mut seen = Vec::new();
        for (i, r) in doc.tables.quarters.iter().enumerate() {
            // saturate: a row without a quarter is before the first
            let q = r.quarter.map_or(0, Quarter::number);
            if q > last_q {
                e.push(FieldError::new(
                    format!("{quarters}[{i}].{}", line.quarter.name()),
                    format!(
                        "Квартал {q} не закінчився до початку обліку {}: дохід цього кварталу записується документами програми",
                        start.format("%d.%m.%Y")
                    ),
                ));
            }
            if seen.contains(&q) {
                e.push(FieldError::new(
                    format!("{quarters}[{i}].{}", line.quarter.name()),
                    "Квартал уже є в таблиці",
                ));
            }
            seen.push(q);
            for (f, v) in [
                (line.income.name(), r.income),
                (line.income_excess.name(), r.income_excess),
            ] {
                if v.is_some_and(|v| v.is_negative()) {
                    e.push(FieldError::new(
                        format!("{quarters}[{i}].{f}"),
                        "Сума доходу не може бути від'ємною",
                    ));
                }
            }
        }
        let h = &doc.header;
        let f = OpeningHeader::F;
        for (name, v) in [
            (f.single_tax.name(), h.single_tax),
            (f.military_levy.name(), h.military_levy),
        ] {
            if v.is_some_and(|v| v.is_negative()) {
                e.push(FieldError::new(name, "Сума не може бути від'ємною"));
            }
        }
        if prev_period(start).is_none()
            // saturate: a blank field of a draft is zero here; the check reports the blank field itself
            && (!h.single_tax.unwrap_or_default().is_zero()
                // saturate: a blank field of a draft is zero here; the check reports the blank field itself
                || !h.military_levy.unwrap_or_default().is_zero())
        {
            e.push(FieldError::new(
                f.single_tax.name(),
                "Облік починається в I кварталі: декларації за попередній період цього року немає",
            ));
        }
        esv_errors(ctx, doc, e)?;
        fixed_errors(ctx, doc, e)?;
        // One set of opening data a year.
        if let Some(other) = opening::of_year(ctx, &doc.doc.org, kernel::Year::of(start))?
            && other.doc != doc.doc.id
        {
            e.push(FieldError::new(
                "date",
                format!(
                    "Вступні дані єдиного податку за {} рік уже введено документом {}: змініть його",
                    start.year(),
                    other.number
                ),
            ));
        }
        Ok(())
    }
}

/// Registers the document type with its invariants.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(OpeningDoc)
        .typed::<Opening>()
        .invariants()
        // An opening is a manual entry: it stays out of the bricks of its section and is granted by
        // `manual_entries`.
        .restricted();
    m.contribute::<engine::access::Grants>(OPENING_TO_MANUAL_ENTRIES);
    // Supplies the data «до початку обліку» of the frame of a year.
    m.contribute::<dyn engine::ports::PreStartSource>(opening::OpeningPreStart);
    m.menu(Menu::place(
        ItemRef::of::<Opening>(),
        Placement::new("reporting", "documents", 55)
            .label("Вступні дані єдиного податку")
            .visible(for_single_tax()),
    ));
}

/// Every action on «Вступні дані єдиного податку» is granted by the core brick «Ручні операції й
/// введення залишків».
const OPENING_TO_MANUAL_ENTRIES: engine::access::Grant = engine::access::Grant::into_brick(
    engine::access::bricks::MANUAL_ENTRIES,
    &[engine::access::Part::doc::<Opening>(
        engine::access::Level::Work,
    )],
);
