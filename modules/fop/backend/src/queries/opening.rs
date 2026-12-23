//! The opening data of a single tax payer whose accounting in chekchek starts after 1 January
//! (document «Вступні дані єдиного податку»): the income of the start year before the start, by
//! quarters, and the single tax and the military levy of the last declaration filed before the
//! start.
//!
//! The limit of the group applies to the income of the calendar year (п. 291.4 ПКУ), the
//! declaration of the 3rd group is cumulative from the start of the year (п. 294.1, 296.7 ПКУ), and
//! its rows 13 / 24 (J0103509 — 09 / 20) are the tax and the levy accrued for the previous
//! reporting period (the form of наказ МФУ № 578 у ред. наказу № 57). The income book of chekchek
//! begins on the first day of accounting, so these amounts come from the opening data: dated data,
//! one posted document per year.

use crate::registers::fop_income::IncomeKind;
use chrono::Datelike;
use engine::notice::Notice;
use engine::prelude::*;

use crate::rules::notices::FopNotice;
use kernel::OnDate;
use kernel::{Year, dates};

use engine::typed::{FieldSet, Kind};

use crate::documents::fop_opening::{
    Opening as OpeningDocKind, OpeningHeader, OpeningTables, Quarter,
};
use crate::domain::decl_period::DeclPeriod;
use crate::domain::declaration::IncomeByRows;
use crate::model::status::{EsvExemption, RateClass, Timeline};

/// Income of one quarter before the start of accounting.
#[derive(Debug, Clone, PartialEq)]
pub struct OpeningQuarter {
    pub quarter: u32,
    /// The day the income counts on: the last day of the quarter, or the day before the start
    /// of accounting for the quarter of the start.
    pub as_of: Date,
    /// Income at the rate of the group (within the limit).
    pub income: Amount,
    /// Income at 15 % (a FOP) or at the double rate (a legal entity): over the limit or in
    /// violation of the conditions.
    pub excess: Amount,
}

/// ЄСВ за себе for a month of the start year before accounting starts: annex 1 and row 21 of the
/// annual declaration cover every month of the year in which the person was an entrepreneur
/// (п. 296.3 ПКУ; ч. 8 ст. 9 Закону № 2464-VI: the reporting period is the calendar year), but
/// chekchek saw only the months from the start.
#[derive(Debug, Clone, PartialEq)]
pub struct OpeningEsv {
    pub period: Period,
    /// The base the payer chose for the month (not less than the minimum wage of the month).
    pub base: Amount,
    /// The exemption of the month (`NotExempt` means the contribution is due).
    pub exempt: EsvExemption,
}

/// The single tax and the military levy of groups 1–2 for a month before the start of accounting:
/// the advance and the levy that the annual declaration takes for the month.
#[derive(Debug, Clone, PartialEq)]
pub struct OpeningFixed {
    pub period: Period,
    pub single_tax: Amount,
    pub military_levy: Amount,
}

/// The posted opening data of a year.
#[derive(Debug, Clone, PartialEq)]
pub struct Opening {
    pub doc: Id,
    pub number: String,
    /// The first day of accounting in the program (the document date).
    pub start: Date,
    pub quarters: Vec<OpeningQuarter>,
    /// The last reporting period of the declaration that ended before the start.
    pub prev_period: Option<DeclPeriod>,
    /// Row 12 (J0103509 — 08) of the declaration of `prev_period`.
    pub single_tax: Amount,
    /// Row 23 (J0103509 — 19) of the declaration of `prev_period`.
    pub military_levy: Amount,
    /// ЄСВ за себе of the months before the start, by month.
    pub esv: Vec<OpeningEsv>,
    /// The accountant confirmed the bases of ЄСВ before the start (`esvChecked`).
    pub esv_checked: bool,
    /// The single tax and the levy of groups 1–2 of the months before the start.
    pub fixed: Vec<OpeningFixed>,
    /// For the 3rd group and a legal entity: the single tax and the levy for the months of the
    /// start quarter before the start, already accrued by the previous program (in the opening
    /// balances of 641 / 642). The closing of the quarter accrues the rest.
    pub start_quarter_single_tax: Amount,
    pub start_quarter_military_levy: Amount,
}

/// The last quarter end of the year strictly before `start`: the reporting period of the last
/// declaration before the start (`None` if the start is in the first quarter).
pub fn prev_period(start: Date) -> Option<DeclPeriod> {
    // Full quarters before the quarter of the start.
    let full = (start.month() - 1) / 3;
    DeclPeriod::of_month(full * 3)
}

/// The day the income of quarter `q` of the opening data counts on.
pub fn as_of(start: Date, q: Quarter) -> Date {
    let end = Period::from_parts(Year::of(start), q.last_month()).last_day();
    end.min(kernel::dates::prev_day(start))
}

impl Opening {
    /// Income (within the limit and over it) counted on or before `to` and on or after `from`.
    pub fn income_between(&self, from: Date, to: Date) -> Amount {
        self.quarters
            .iter()
            .filter(|q| q.as_of >= from && q.as_of <= to)
            .fold(Amount::ZERO, |a, q| a + q.income + q.excess)
    }

    /// Adds the income of the quarters within `[from, to]` to the rows of the declaration by the
    /// status on the first day of accounting (the group and the rate the payer had before the start
    /// are those of the first status in chekchek).
    pub fn add_to(
        &self,
        out: &mut IncomeByRows,
        timeline: &Timeline,
        legal: bool,
        from: Date,
        to: Date,
    ) {
        let status = timeline.on(self.start).map(OnDate::into_value);
        let group = status.and_then(|s| s.group);
        let normal = status.map(|s| s.normal_class());
        let normal = match normal {
            Some(RateClass::Fixed) | None => None,
            c => c,
        };
        for q in self
            .quarters
            .iter()
            .filter(|q| q.as_of >= from && q.as_of <= to)
        {
            if !q.income.is_zero() {
                // The opening data are income without a kind of its own (over the limit it goes to
                // row 02 of J0103509, like a manual record).
                out.add(IncomeKind::Manual, normal, group, q.income);
            }
            if !q.excess.is_zero() {
                // saturate: without a normal rate class, the income over the limit takes the 15 %
                // class
                let class = normal.unwrap_or(RateClass::R15).excess_for(legal);
                out.add(IncomeKind::Manual, Some(class), group, q.excess);
            }
        }
    }

    /// The single tax and the levy already accrued before the start for the months of `quarter_end`
    /// (the last month of a quarter): those of the opening data when the start is inside that
    /// quarter, else zero.
    pub fn accrued_before_start(&self, quarter_end: Period) -> (Amount, Amount) {
        let q_start = quarter_end.quarter_start();
        if q_start.first_day() < self.start && self.start <= quarter_end.last_day() {
            (
                self.start_quarter_single_tax,
                self.start_quarter_military_levy,
            )
        } else {
            (Amount::ZERO, Amount::ZERO)
        }
    }

    /// The fixed tax and the levy of a month before the start, if the opening data have it.
    pub fn fixed_of(&self, p: Period) -> Option<&OpeningFixed> {
        self.fixed
            .iter()
            .find(|f| f.period == p && p.last_day() < self.start)
    }

    /// ЄСВ за себе of a month before the start, if the opening data have it.
    pub fn esv_of(&self, p: Period) -> Option<&OpeningEsv> {
        self.esv
            .iter()
            .find(|e| e.period == p && p.last_day() < self.start)
    }

    /// Rows 12 and 23 (J0103509 — 08 and 19) of the declaration of `prev_period`.
    pub fn prev_rows(&self, legal: bool) -> crate::domain::declaration::DeclRows {
        crate::domain::declaration::DeclRows::accrued(legal, self.single_tax, self.military_levy)
    }
}

/// The posted opening data of an organization for a year (the latest posted document wins).
pub fn of_year(ctx: &dyn engine::BoundedReads, org: &Id, year: Year) -> Result<Option<Opening>> {
    if ctx.app().document_meta(OpeningDocKind::CODE).is_none() {
        return Ok(None);
    }
    // Read through the index of documents by period.
    let docs =
        ctx.documents_of_period(org, OpeningDocKind::CODE, year.first_day(), year.last_day())?;
    let mut found = None;
    for d in docs {
        let Some(full) = ctx.document_opt(&d.id)? else {
            continue;
        };
        found = Some(read(&full)?);
    }
    Ok(found)
}

/// The opening data of a document.
pub fn read(doc: &Document) -> Result<Opening> {
    let start = doc.date;
    let mut quarters = Vec::new();
    for r in doc.table_draft(OpeningTables::F.quarters).strict()? {
        let Some(q) = r.quarter else {
            continue;
        };
        quarters.push(OpeningQuarter {
            quarter: q.number(),
            as_of: as_of(start, q),
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            income: r.income.unwrap_or_default(),
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            excess: r.income_excess.unwrap_or_default(),
        });
    }
    quarters.sort_by_key(|q| q.quarter);
    let mut esv = Vec::new();
    for r in doc.table_draft(OpeningTables::F.esv_months).strict()? {
        let Some(period) = r.period else {
            continue;
        };
        esv.push(OpeningEsv {
            period,
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            base: r.base.unwrap_or_default(),
            // saturate: a blank exemption from ЄСВ is none (the default of the field)
            exempt: r.exempt.unwrap_or(EsvExemption::NotExempt),
        });
    }
    esv.sort_by_key(|e| e.period);
    let mut fixed = Vec::new();
    for r in doc.table_draft(OpeningTables::F.fixed_months).strict()? {
        let Some(period) = r.period else {
            continue;
        };
        fixed.push(OpeningFixed {
            period,
            // saturate: a blank amount of a row is 0 (the form shows 0,00)
            single_tax: r.month_single_tax.unwrap_or_default(),
            // saturate: a blank amount of a row is 0 (the form shows 0,00)
            military_levy: r.month_military_levy.unwrap_or_default(),
        });
    }
    fixed.sort_by_key(|f| f.period);
    let h = OpeningHeader::read_draft(&doc.header).strict()?;
    Ok(Opening {
        doc: doc.id,
        number: doc.number.clone(),
        start,
        quarters,
        prev_period: prev_period(start),
        // saturate: a blank field of a draft counts as zero, as in the form and in the
        // recalculation
        single_tax: h.single_tax.unwrap_or_default(),
        // saturate: a blank field of a draft counts as zero, as in the form and in the
        // recalculation
        military_levy: h.military_levy.unwrap_or_default(),
        esv,
        esv_checked: h.esv_checked == Some(true),
        fixed,
        // saturate: a blank field is 0 (the form shows 0,00): nothing accrued
        start_quarter_single_tax: h.start_quarter_single_tax.unwrap_or_default(),
        // saturate: a blank field is 0 (the form shows 0,00): nothing accrued
        start_quarter_military_levy: h.start_quarter_military_levy.unwrap_or_default(),
    })
}

/// The module's port of the year frame: the «Вступні дані єдиного податку» of the year are the
/// module's data «до початку обліку», and the frame tells the forms of the year that they exist;
/// the module still reads its own document for its amounts.
pub struct OpeningPreStart;

impl engine::ports::PreStartSource for OpeningPreStart {
    fn pre_start(
        &self,
        ctx: &dyn engine::PostingReads,
        frame: &engine::year_frame::YearFrame,
    ) -> Result<engine::year_frame::PreStartData> {
        let mut data = engine::year_frame::PreStartData::default();
        if let Some(o) = of_year(ctx, frame.org(), frame.year())? {
            data.entries.push(engine::year_frame::PreStartEntry {
                part: engine::year_frame::PreStartPart::Module {
                    code: OpeningDocKind::CODE.to_string(),
                },
                label: format!("Вступні дані єдиного податку {}", o.number),
                document: Some(o.doc),
                to: dates::prev_day(o.start),
            });
        }
        Ok(data)
    }
}

/// The day in the year of `start` from which, by the statuses, the person is an entrepreneur and
/// pays ЄСВ за себе: the date of the state registration of a status if it is in the year, otherwise
/// 1 January (a FOP registered earlier). The month of the registration counts in full. For the 1st
/// or the 2nd group it is on the general system and is due only with income, so the default starts
/// with the next month (пп. 298.1.2 абз. 1 ПКУ, п. 2 ч. 1 ст. 7 Закону № 2464-VI); the accountant
/// moves the date back to enter the base of a month with income.
pub fn default_esv_from(timeline: &Timeline, start: Date) -> Date {
    let jan1 = dates::first_day_of_year(start);
    timeline
        .records
        .iter()
        .filter_map(|s| s.esv_due_from())
        .filter(|r| r.year() == start.year())
        .min()
        // saturate: no status before: the year from January 1
        .map_or(jan1, |r| r.max(jan1))
}

/// The months of the start year before accounting starts (`start`) for which ЄСВ за себе is due
/// from `from`: every month that ends before the start (the start month is in chekchek).
pub fn esv_months_before(from: Date, start: Date) -> Vec<Period> {
    let mut out = Vec::new();
    if from.year() != start.year() {
        return out;
    }
    let mut p = Period::of(from);
    while p.last_day() < start {
        out.push(p);
        p = p.next();
    }
    out
}

/// Whether a month of ЄСВ за себе before the start is as chekchek fills it: due, with the minimum
/// base of the month (`EsvRates::min_base`). This is the one predicate of «бази ЄСВ до початку
/// обліку взято типовими» (`fop.opening_esv_unchecked`): the warning of the document «Вступні дані
/// єдиного податку» and the remark of the declaration and its XML. A month the accountant changed
/// (a larger base, an exemption) is the accountant's own fact, not the default.
pub fn esv_month_is_default(
    ctx: &dyn engine::BoundedReads,
    period: Period,
    exempt: Option<EsvExemption>,
    base: Amount,
) -> Result<bool> {
    Ok(!EsvExemption::exempts(exempt)
        && base == crate::model::rates::EsvRates::load(ctx, period)?.min_base())
}

/// Why the annual amounts of ЄСВ за себе of `year` are assumed: the opening data took the minimum
/// base for months before the start of accounting, and the accountant has not confirmed them
/// (chekchek's default, not a fact). `None` if there is nothing to warn about.
pub fn esv_default_warning(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    year: Year,
) -> Result<Option<Notice>> {
    let Some(o) = of_year(ctx, org, year)? else {
        return Ok(None);
    };
    if o.esv_checked || o.esv.is_empty() {
        return Ok(None);
    }
    let mut takes_default = false;
    for m in &o.esv {
        takes_default |= esv_month_is_default(ctx, m.period, Some(m.exempt), m.base)?;
    }
    if !takes_default {
        return Ok(None);
    }
    let (first, last) = (o.esv[0].period, o.esv[o.esv.len() - 1].period);
    Ok(Some(Notice::new(
        FopNotice::OpeningEsvUnchecked,
        format!(
            "ЄСВ за себе за {} — {} (до початку обліку) взято з документа «Вступні дані єдиного податку» {}: типово мінімальна база кожного місяця. Звірте бази й звільнення з поданою звітністю чи карткою платника і позначте в документі «Бази ЄСВ до початку обліку звірено» — додаток 1 і рядок 21 декларації охоплюють увесь рік (п. 296.3 ПКУ, ч. 8 ст. 9 Закону № 2464-VI)",
            first.label_ua(),
            last.label_ua(),
            o.number
        ),
    )))
}

/// Why the amounts of `year` are incomplete: accounting in chekchek starts after 1 January of the
/// year, the payer is on the single tax on the start day, and no opening data are posted. `None` if
/// nothing is missing.
pub fn missing_warning(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    year: Year,
) -> Result<Option<Notice>> {
    let Some(start) = engine::closing::accounting_start(ctx, org)? else {
        return Ok(None);
    };
    if !year.contains(start) || (start.month() == 1 && start.day() == 1) {
        return Ok(None);
    }
    if Timeline::load(ctx, org)?.single_on(start).is_none() || of_year(ctx, org, year)?.is_some() {
        return Ok(None);
    }
    Ok(Some(Notice::new(
        FopNotice::OpeningMissing,
        format!(
            "Облік у програмі починається з {}: дохід з 1 січня до цієї дати, податок за попередній звітний період (рядки 13 і 24 декларації) і ЄСВ за себе за місяці до початку обліку програмі невідомі. Внесіть документ «Вступні дані єдиного податку» — без нього ліміт доходу, декларація наростаючим підсумком і річний додаток 1 (рядок 21) занижені (п. 291.4, 296.3 ПКУ)",
            start.format("%d.%m.%Y")
        ),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }

    #[test]
    fn the_previous_period_is_the_last_quarter_end_before_the_start() {
        assert_eq!(prev_period(d("2026-07-01")), Some(DeclPeriod::H1));
        assert_eq!(prev_period(d("2026-08-15")), Some(DeclPeriod::H1));
        assert_eq!(prev_period(d("2026-10-01")), Some(DeclPeriod::M9));
        assert_eq!(prev_period(d("2026-04-01")), Some(DeclPeriod::Q1));
        assert_eq!(prev_period(d("2026-02-10")), None);
        assert_eq!(prev_period(d("2026-01-01")), None);
    }

    #[test]
    fn a_quarter_counts_on_its_last_day_or_on_the_day_before_the_start() {
        assert_eq!(as_of(d("2026-07-01"), Quarter::Q1), d("2026-03-31"));
        assert_eq!(as_of(d("2026-07-01"), Quarter::Q2), d("2026-06-30"));
        assert_eq!(as_of(d("2026-08-15"), Quarter::Q3), d("2026-08-14"));
    }
}
