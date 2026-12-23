//! The clarifying calculation of VAT liabilities that corrects errors the payer found itself
//! (уточнюючий розрахунок J0217026 / F0217026, наказ МФУ № 21 у ред. наказу № 400; ПКУ ст. 50): the
//! `vat.correctionPlan.get` plan and the `vat.correction` document «Уточнюючий розрахунок з ПДВ».
//!
//! * column 4 is the period's filed revision (`crate::vat_return::queries::filed`): the return, or
//!   column 5 of the last calculation (Порядок № 21 розд. VI п. 2). Column 5 is the period computed
//!   from the books now (line 16.1 from the previous period's filed revision, line 16.2 as filed,
//!   the п. 200¹.3 ПКУ amount on the day of the calculation, lines 20.1 / 20.2 from the settings,
//!   limited by the new line 20). Column 6 = column 5 − column 4, with the sign (розд. VI п. 4 says
//!   «absolute value», but п. 5 and lines 18.1, 18.2 need the sign: «стало − було», «(перевірити)»
//!   against a DPS file);
//! * a change of line 21 is traced through the following filed periods (розд. VI п. 5–6): if it
//!   changes line 18 or 20.2 of one of them, a calculation is needed for each such period
//!   (`chain`), otherwise the difference goes to line 16.2 of the return for the calculation's
//!   month (`routed`);
//! * the 3 % fine on the underpayment (ПКУ п. 50.1 пп. «а»; line 18.1, розд. VI п. 7) is posted Dt
//!   948 Ct 641 «ПДВ». It is not charged under the relief of пп. 69.38 підрозд. 10 розд. XX ПКУ as
//!   of the calculation day (dated norm `tax_self_correction_relief`); an error from the martial
//!   law period is not exempt by itself (п. 69.1 applies only when the payer could not fulfil the
//!   obligation in time);
//! * the DPS charges late payment interest (ПКУ пп. 129.1.3, п. 129.4 абз. 3: from the 91st
//!   calendar day after the payment deadline through the day of payment, 100 % of the NBU discount
//!   rate per annum on the underpayment including the fine); the program shows a forecast;
//! * line 18.2: a decrease of line 18 reduces the period's unpaid liabilities recorded by the
//!   Treasury (what remains after the payments, oldest liabilities first).

pub mod print {
    pub mod vat_correction;
}

mod auto;
mod model;
mod plan;

pub use auto::{Drafted, changed_lines, draft_for, policy_change_warning, whole};
pub use model::{
    CarryMode, CorrectionFigures, CorrectionLine, D2StornoRow, VatCorrection, VatCorrectionHeader,
    VatCorrectionTables,
};
pub use plan::{Plan, PlanFiled, PlanLine, plan};

use plan::shortfall_text;

use chrono::Duration;
use engine::ModuleBuilder;
use engine::acc;
use engine::calendar::{NormCalendar, PaymentCount};
use engine::document::Phase;
use engine::norms::NormKind;
use engine::norms::keys::{Norm, NormSwitch, NotInForce, def};
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{AnyDocRef, DocDraft, DocInvariants, FieldSet, Kind, TableId, TypedRow};
use kernel::{Days, Exact, Month, Share, Year};

use crate::model::rates::ua_date;
use crate::rules::VatNotice;
use crate::vat_return::domain::layers::Layer;
use crate::vat_return::domain::lines::{L18, L20_2};
use crate::vat_return::queries::filed::Filed;

/// Registers the document and its print form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(VatCorrection)
        .place("vat", 50)
        .print(print::vat_correction::VatCorrectionForm)
        .typed::<VatCorrection>()
        .invariants();
}

pub const VAT_CORRECTION: &str = <VatCorrection as Kind>::CODE;
/// The table of lines of the calculation.
pub const LINES_TABLE: TableId<CorrectionLine, VatCorrectionTables> = VatCorrectionTables::F.lines;
/// The storno rows of Д2 of the calculation.
pub const D2_TABLE: TableId<D2StornoRow, VatCorrectionTables> =
    VatCorrectionTables::F.negative_value;

/// The note of a calculation before 01.01.2017, when [`INTEREST_DAYS`] and [`INTEREST_SHARE`] are
/// not in force: the interest of a self-correction was another rule (a limitation of the
/// program).
pub const INTEREST_BEFORE_2017: &str = "Пеню за самостійне виправлення для розрахунків, складених до 01.01.2017, програма не рахує: до Закону № 1797-VIII її нараховували за весь період заниження з розрахунку 120 % облікової ставки НБУ на день заниження (пп. 129.1.2, п. 129.4 ПКУ в редакції до 01.01.2017), а з 01.09.2015 не нараховували, якщо уточнення подано протягом 90 днів після граничного строку сплати (п. 129.9). Розрахуйте пеню вручну.";

/// Days after the payment deadline before the interest of a self-correction (пп. 129.1.3 ПКУ).
pub const INTEREST_DAYS: Norm<Days, NotInForce> = Norm::days(def(
    "vat.tax_self_correction_interest_days",
    "Пеня при самостійному виправленні: календарних днів після граничного строку сплати",
    NormKind::Integer,
    None,
))
.or_not_in_force();
/// The norm kind used to describe a parameter kept as a fraction (the name of a kind, not a
/// number).
const FRACTION: NormKind = NormKind::Decimal;

/// The share of the NBU rate charged as interest on a self-correction (п. 129.4 абз. 3 ПКУ).
pub const INTEREST_SHARE: Norm<Share, NotInForce> = Norm::share(def(
    "vat.tax_self_correction_interest_share",
    "Пеня при самостійному виправленні, частка облікової ставки НБУ",
    FRACTION,
    Some(4),
))
.or_not_in_force();
/// The NBU discount rate, a fraction per annum (for the п. 129.4 ПКУ interest). There is no
/// built-in version yet; without it the interest forecast is not computed (`plan.rs` adds a note
/// for the accountant). It is read as the exact number of its version.
pub const NBU_RATE: Norm<Exact, NotInForce> = Norm::number(
    def(
        "vat.nbu_discount_rate",
        "Облікова ставка НБУ, частка річних",
        FRACTION,
        None,
    )
    .with_unit(engine::norms::NormUnit::Rate),
)
.or_not_in_force();

/// The ban on clarifying calculations that decrease the liabilities or declare a refund for periods
/// before a given month (пп. 69.1 підрозд. 10 розд. XX ПКУ, Закон № 2260-IX). It is in force while
/// martial law lasts (the core switch `martial_law`).
pub const DECREASE_BAN: NormSwitch = NormSwitch::new(def(
    "vat.correction_decrease_ban",
    "Заборона уточнюючих розрахунків з ПДВ на зменшення за періоди до лютого 2022 року (пп. 69.1 підрозд. 10 розд. XX ПКУ)",
    NormKind::Integer,
    None,
));
/// The first month that the ban of [`DECREASE_BAN`] does not cover: a calculation for an earlier
/// period is rejected («за звітні (податкові) періоди до лютого 2022 року»).
pub const DECREASE_BAN_BEFORE: Norm<Period, NotInForce> = Norm::month(def(
    "vat.correction_decrease_ban_before",
    "Заборона уточнюючих розрахунків з ПДВ на зменшення: перший місяць, на який вона не поширюється (РРРР-ММ)",
    NormKind::Code,
    None,
))
.or_not_in_force();

/// The descriptions of the clarifying calculation's parameters, checked on write
/// (`norms.versions.set`): a value that is not a number of the kind is rejected, so the calculation
/// reads it without a fallback for a malformed value. The limitation period of п. 102.1 ПКУ, the
/// fine of п. 50.1 ПКУ and its relief under martial law are norms of the core
/// (`engine::norms::keys::TAX_*`), shared by every tax.
pub const CORRECTION_NORM_DEFS: &[engine::norms::NormDef] = &engine::norms::in_group(
    engine::norms::NormGroup::Vat,
    [
        INTEREST_DAYS.def(),
        INTEREST_SHARE.def(),
        NBU_RATE.def(),
        DECREASE_BAN.def(),
        DECREASE_BAN_BEFORE.def(),
    ],
);

/// The filing deadline of the return whose reporting period ends in the month `period` (a month, or
/// the quarter of a ФОП, пп. 49.18.2 ПКУ: 40 calendar days), moved from a day off (п. 49.20 ПКУ).
pub fn return_filing_deadline(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    cal: &NormCalendar,
    period: Period,
) -> Result<Date> {
    crate::vat_return::queries::declaration::span_of(ctx, org, period)?.filing_deadline(cal)
}

/// The payment deadline of the return whose reporting period ends in the month `period` (п. 57.1,
/// 203.2 ПКУ; for a ФОП quarter, counted from its filing deadline).
pub fn return_payment_deadline(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    cal: &NormCalendar,
    period: Period,
    count: PaymentCount,
) -> Result<Date> {
    let span = crate::vat_return::queries::declaration::span_of(ctx, org, period)?;
    Ok(span.deadlines(cal, count)?.pay)
}

/// The storno rows of Д2 kept in the document.
pub fn d2_rows_of(doc: &Document) -> Result<Vec<Layer>> {
    let mut out = Vec::new();
    for r in doc.table_draft(D2_TABLE).strict()? {
        let p = |m: Option<Month>, y: Option<Year>| -> Option<Period> {
            // saturate: a row without a valid month and year has no period of origin
            Period::new(y?.get(), m?.get()).ok()
        };
        let (Some(origin), Some(drawn)) = (
            p(r.origin_month, r.origin_year),
            p(r.drawn_month, r.drawn_year),
        ) else {
            continue;
        };
        out.push(Layer {
            origin,
            // saturate: a row without ІПН has none
            ipn: r.ipn.unwrap_or_default(),
            drawn,
            // saturate: a blank amount in a row is zero, as the form shows it
            amount: r.amount.unwrap_or(Amount::ZERO),
            // saturate: a blank amount in a row is zero, as the form shows it
            debt_offset: r.debt_offset.unwrap_or(Amount::ZERO),
            // saturate: a blank amount in a row is zero, as the form shows it
            refund: r.refund.unwrap_or(Amount::ZERO),
            // saturate: a blank amount in a row is zero, as the form shows it
            carry: r.carry.unwrap_or(Amount::ZERO),
        });
    }
    Ok(out)
}

/// Whether the calculation is in the journal of submissions.
pub fn exported(
    ctx: &dyn engine::BoundedReads,
    doc: &Id,
) -> Result<Option<regforms::journal::Submission>> {
    if !regforms::in_app(ctx.app()) {
        return Ok(None);
    }
    regforms::filing::document_submission(ctx, None, None, doc)
}

/// Fills the calculation's lines from its [`plan`] over the books (the filed revision, the
/// payments, the earlier calculations). This is the «Заповнити» command (`vat.correction.fill`),
/// which the form runs on a new draft and on an accepted change of the plan's inputs
/// ([`plan_inputs`]). An exported calculation keeps its lines ([`keep_exported`]).
pub fn fill_plan(ctx: &dyn PostingReads, doc: &mut Document) -> Result<()> {
    if keep_exported(ctx, doc)? {
        return Ok(());
    }
    let Some(period) = period_of(doc)? else {
        return Ok(());
    };
    if period >= Period::of(doc.date) {
        return Ok(());
    }
    let p = plan(ctx, &doc.org, period, doc.date, Some(doc))?;
    if p.action != plan::Action::None || !p.lines.is_empty() {
        fill_from_plan(doc, &p)?;
    }
    Ok(())
}

/// The inputs of the calculation plan besides the books: the period, the date and the two amounts
/// the accountant may enter. The form runs «Заповнити» when they change (`onChange`).
fn plan_inputs() -> [&'static str; 4] {
    let f = VatCorrectionHeader::F;
    [
        "date",
        f.period.name(),
        f.sea_amount.name(),
        f.liability_reduction.name(),
    ]
}

/// An exported calculation keeps its lines; only the DPS registration number may change (a change
/// to any other field is rejected). Returns `true` when `doc` is exported and its lines were
/// restored. It reads by the document's key, on every recalculation and save
/// ([`DocumentType::fill`]).
fn keep_exported(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<bool> {
    if let Some(old) = ctx.document_opt(&doc.id)?
        && let Some(s) = exported(ctx, &doc.id)?
    {
        let f = VatCorrectionHeader::F;
        let editable: [engine::typed::FieldName; 3] = [
            f.period.into(),
            f.sea_amount.into(),
            f.liability_reduction.into(),
        ];
        let editable_changed = old.date != doc.date
            || old.comment != doc.comment
            || editable
                .iter()
                .any(|f| old.header.get(f.as_ref()) != doc.header.get(f.as_ref()));
        if editable_changed {
            return Err(Error::business(exported_text(&old, &s)));
        }
        for f in CorrectionFigures::key_list() {
            match old.header.get(f) {
                Some(v) => {
                    doc.header.insert(f.to_string(), v.clone());
                }
                None => {
                    doc.header.remove(f);
                }
            }
        }
        doc.tables = old.tables.clone();
        return Ok(true);
    }
    Ok(false)
}

/// «Уточнюючий розрахунок з ПДВ». Posting books the fine Dt 948 Ct 641 «ПДВ» on the date of the
/// calculation. The fill command computes the lines, saving does not; once the calculation is
/// exported, only the registration number of the DPS may be entered.
fn fill_from_plan(doc: &mut Document, p: &Plan) -> Result<()> {
    let figures = CorrectionFigures {
        basis: p.basis.clone(),
        already_corrected: p.already_corrected,
        carry_mode: Some(p.carry_mode),
        routed_amount: p.routed_amount,
        affected_periods: p
            .affected_periods
            .iter()
            .map(|q| q.to_string())
            .collect::<Vec<_>>()
            .join(", "),
        underpayment: p.underpayment,
        overpayment: p.overpayment,
        penalty_rate: Share::new(p.penalty_rate.value().normalize())
            .map_err(|e| Error::internal(e.to_string()))?,
        penalty: p.penalty,
        penalty_note: p.penalty_note.clone(),
        interest_forecast: p.interest_forecast,
        payment_shortfall: p.payment_shortfall,
        unpaid_liabilities: p.unpaid_liabilities,
        liability_reduction_applied: p.liability_reduction,
        sea_amount_used: p.sea_amount,
    };
    figures.write(&mut doc.header);
    let lines: Vec<CorrectionLine> = p
        .lines
        .iter()
        .map(|l| CorrectionLine {
            code: Some(l.code.clone()),
            label: Some(l.label.clone()),
            base_before: l.base_before,
            base_after: l.base_after,
            base_diff: l.base_diff,
            vat_before: l.vat_before,
            vat_after: l.vat_after,
            vat_diff: l.vat_diff,
        })
        .collect();
    let d2: Vec<D2StornoRow> =
        p.d2.iter()
            .map(|l| {
                Ok(D2StornoRow {
                    origin_month: Some(month_of(l.origin)?),
                    origin_year: Some(year_of(l.origin)?),
                    ipn: Some(l.ipn.clone()),
                    drawn_month: Some(month_of(l.drawn)?),
                    drawn_year: Some(year_of(l.drawn)?),
                    amount: l.amount,
                    debt_offset: l.debt_offset,
                    refund: l.refund,
                    carry: l.carry,
                })
            })
            .collect::<Result<_>>()?;
    // The tables are computed from scratch, so no key of an earlier row remains.
    doc.tables.shift_remove(LINES_TABLE.name());
    doc.tables.shift_remove(D2_TABLE.name());
    doc.set_table(LINES_TABLE, &lines);
    doc.set_table(D2_TABLE, &d2);
    Ok(())
}

fn month_of(p: Period) -> Result<Month> {
    Month::new(p.month()).map_err(|e| Error::internal(e.to_string()))
}

fn year_of(p: Period) -> Result<Year> {
    Year::new(p.year()).map_err(|e| Error::internal(e.to_string()))
}

/// The period being clarified; `None` if blank (saving asks for it); a value that is not a month is
/// an error of the field.
fn period_of(doc: &Document) -> Result<Option<Period>> {
    doc.header.read(VatCorrectionHeader::F.period)
}

fn exported_text(doc: &Document, s: &regforms::journal::Submission) -> String {
    format!(
        "Уточнюючий розрахунок {} уже вивантажено у файл {}: для нового виправлення складіть новий уточнюючий розрахунок",
        doc.number, s.file_name
    )
}

impl DocumentType for VatCorrection {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            VAT_CORRECTION,
            "Уточнюючий розрахунок з ПДВ",
            "Уточнюючі розрахунки з ПДВ",
        )
        .number_prefix("УР-")
        // Posting writes entries and does not move any register.
        .writes_entries()
        // розділ «ПДВ», після коригувань вхідних ПН
        .command(
            DocumentCommand::new(crate::usecases::CORRECTION_FILL, "Заповнити")
                .hint("Графи 4–6, недоплата, штраф і прогноз пені за даними обліку й поданою декларацією періоду")
                .needs(&[VatCorrectionHeader::F.period.name()])
                .on_new()
                .on_change(&plan_inputs()),
        )
        .header_of::<VatCorrectionHeader>()
        .tables_of::<VatCorrectionTables>()
    }

    /// An exported calculation keeps its lines ([`keep_exported`], a read by a key). The lines from
    /// the books ([`fill_plan`]) are «Заповнити», which the form runs once the period is chosen and
    /// when the plan's inputs change.
    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        keep_exported(ctx, doc).map(drop)
    }

    fn fill_command(&self) -> Option<&'static str> {
        Some(crate::usecases::CORRECTION_FILL)
    }

    /// [`Phase::Edit`]: warns of a payment short of the calculation's liabilities as its field states it (the draft as its last recalculation wrote it; a posted calculation whose payments are not read again: one exported, or of no earlier period). [`Phase::Withdraw`]: an exported calculation cannot be unposted. The posting rules are the structure's invariants (`DocInvariants`). The shortfall over the payments entered since is checked on posting ([`Self::check_books`]).
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit => return Ok(()),
            Phase::Withdraw => {
                return match exported(ctx, &doc.id)? {
                    Some(s) => Err(Error::business(exported_text(doc, &s))),
                    None => Ok(()),
                };
            }
        }
        // A posted calculation is not filled again on posting, so its field may be older than the
        // payments; the posting reports the shortfall over them ([`Self::check_books`]).
        if doc.is_posted() && replans(ctx, doc)?.is_some() {
            return Ok(());
        }
        let short = doc
            .header
            .read(CorrectionFigures::F.payment_shortfall)?
            // saturate: a correction without a shortfall of the payment has none to warn about
            .unwrap_or(Amount::ZERO);
        if short.is_positive() {
            out.notice(Notice::on(
                VatNotice::CorrectionPaymentShortfall,
                FieldError::new(CorrectionFigures::F.penalty.name(), shortfall_text(short)),
            ));
        }
        Ok(())
    }

    /// On posting: the payment short of the liabilities of a calculation not yet exported, over the
    /// payments entered after it was saved ([`plan`]). The payments are other documents, so the
    /// warning belongs to the posting, not the form.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit || !out.shows_warnings() {
            return Ok(());
        }
        if replans(ctx, doc)?.is_none() {
            return Ok(());
        }
        let short = payment_shortfall(ctx, doc)?;
        if short.is_positive() {
            out.notice(Notice::on(
                VatNotice::CorrectionPaymentShortfall,
                FieldError::new(CorrectionFigures::F.penalty.name(), shortfall_text(short)),
            ));
        }
        Ok(())
    }
    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let mut set = MovementSet::new();
        let h = VatCorrectionHeader::read(&doc.header)?;
        let penalty = h.figures.penalty;
        if penalty.is_positive() {
            let tax = crate::invoices::documents::common::vat_tax_ref(ctx)?;
            set.entry(
                acc::entry(
                    acc::FINES_RECOGNIZED.with(None),
                    acc::TAXES.with(Some(tax)),
                    penalty,
                )
                .content(format!(
                    "Штраф за самостійне виправлення помилки (п. 50.1 ПКУ), {} за {}",
                    doc.number,
                    // saturate: a draft without the period names none
                    h.period.map(|p| p.to_string()).unwrap_or_default()
                )),
            );
        }
        Ok(set)
    }
}

/// The payment short of the liabilities of a calculation before its filing (п. 50.1 ПКУ), the one
/// answer for the warning of its posting and for its file J0217026: a calculation not exported yet
/// is planned again over the payments entered after it was saved ([`plan`]), and an exported one
/// keeps its figure.
pub(crate) fn payment_shortfall(ctx: &dyn PostingReads, doc: &Document) -> Result<Amount> {
    Ok(match replans(ctx, doc)? {
        Some(p) => plan(ctx, &doc.org, p, doc.date, Some(doc))?.payment_shortfall,
        None => doc
            .header
            .read(CorrectionFigures::F.payment_shortfall)?
            // saturate: a correction without a shortfall of the payment has none to warn about
            .unwrap_or(Amount::ZERO),
    })
}

/// The period of a calculation whose shortfall is planned again over the payments: an earlier
/// period, and the calculation is not exported (an exported one keeps its figures).
fn replans(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<Period>> {
    Ok(match period_of(doc)? {
        Some(p) if p < Period::of(doc.date) && exported(ctx, &doc.id)?.is_none() => Some(p),
        _ => None,
    })
}

/// The calculation's invariants on its structure (`engine::typed::DocInvariants`): the clarified
/// period (earlier, filed, past the return's deadline, within the п. 102.1 ПКУ limitation), a
/// change in the figures, and the periods before February 2022 (п. 69.1 підрозд. 10 розд. XX ПКУ).
/// An exported calculation keeps its figures. The document is read as a draft, so a malformed
/// period counts as blank.
impl DocInvariants for VatCorrection {
    type Reading = DocDraft<VatCorrection>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        _errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let date = doc.doc.date;
        let period_field = VatCorrectionHeader::F.period.name();
        let Some(period) = doc.header.period else {
            return Err(Error::field(
                period_field,
                "Вкажіть «Період, що уточнюється»: місяць поданої декларації",
            ));
        };
        if period >= Period::of(date) {
            return Err(Error::field(
                period_field,
                "Період, що уточнюється, має бути ранішим за місяць подання уточнюючого розрахунку",
            ));
        }
        if exported(ctx, &doc.doc.id)?.is_some() {
            return Ok(());
        }
        let filed = Filed::load(ctx, &doc.doc.org, Some(AnyDocRef(doc.doc.id)))?;
        let Some(rev) = filed.latest(period) else {
            return Err(Error::business(format!(
                "Декларацію з ПДВ за {} не подано (немає у журналі подань): уточнюючий розрахунок подається до поданої декларації",
                period.label_ua()
            )));
        };
        let deadline =
            return_filing_deadline(ctx, &doc.doc.org, &NormCalendar::load(ctx)?, period)?;
        if date <= deadline {
            return Err(Error::business(format!(
                "До граничного строку подання ({}) помилку виправляють звітною новою декларацією, без штрафу (п. 50.1 ПКУ)",
                ua_date(deadline)
            )));
        }
        let first_filed = filed
            .of(period)
            .first()
            .map(|r| r.submission.d_fill)
            // saturate: a period not filed yet: the deadline of its return
            .unwrap_or(deadline);
        // п. 102.1 ПКУ: the core's limitation period as of the calculation day
        let days = engine::norms::keys::TAX_LIMITATION_DAYS.on(ctx, date)?;
        let last_day = deadline.max(first_filed) + Duration::days(days.get());
        if date > last_day {
            return Err(Error::business(format!(
                "Минув строк давності {} днів (п. 102.1 ПКУ): останній день — {}",
                days.get(),
                ua_date(last_day)
            )));
        }
        let lines = &doc.tables.lines;
        let changed = lines.iter().any(|r| {
            // saturate: a line without a difference changes nothing
            !r.base_diff.unwrap_or(Amount::ZERO).is_zero()
                // saturate: a line without a difference changes nothing
                || !r.vat_diff.unwrap_or(Amount::ZERO).is_zero()
        });
        if !changed {
            let what = rev.describe(ctx)?;
            return Err(Error::business(format!(
                "Показники за {} збігаються з поданими ({what}): уточнювати нічого",
                period.label_ua()
            )));
        }
        // ПКУ пп. 69.1 підрозд. 10 розд. XX: from 27.05.2022 until martial law ends, no clarifying
        // calculation for periods before February 2022 may decrease the liabilities. This reads the
        // switch `vat.correction_decrease_ban` and the month `…_before` on the day of the
        // calculation, and the core switch `martial_law`; before 24.02.2022 there is no martial
        // law, so the ban is not in force.
        let before = if DECREASE_BAN.in_force(ctx, date)?
            && engine::norms::keys::MARTIAL_LAW.on(ctx, date)? == Some(true)
        {
            DECREASE_BAN_BEFORE.on(ctx, date)?
        } else {
            None
        };
        if let Some(before) = before.filter(|b| period < *b) {
            let diff = |code: &crate::vat_return::domain::lines::Line| {
                lines
                    .iter()
                    .find(|r| r.code.as_ref() == Some(code))
                    .and_then(|r| r.vat_diff)
                    // saturate: a line the correction does not change is zero
                    .unwrap_or(Amount::ZERO)
            };
            if diff(&L18).is_negative() || diff(&L20_2).is_positive() {
                return Err(Error::business(format!(
                    "Уточнюючий розрахунок на зменшення податкових зобов'язань чи з бюджетним відшкодуванням за період, раніший за {}, подати не можна до припинення воєнного стану (пп. 69.1 підрозд. 10 розд. XX ПКУ)",
                    before.label_ua()
                )));
            }
        }
        Ok(())
    }
}
