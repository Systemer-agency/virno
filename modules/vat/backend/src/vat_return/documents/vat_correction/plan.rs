//! `vat.correctionPlan.get`: what to file for a period whose books changed after the filing (a
//! clarifying calculation, a «звітна нова» return before the deadline, or nothing), with the
//! п. 50.1 ПКУ fine, the interest forecast and the payment shortfall.

use chrono::{Datelike, Duration};
use engine::prelude::*;
use kernel::{Exact, Rounding, Share};
use schemars::JsonSchema;
use serde::Serialize;

use engine::typed::{AnyDocRef, TypedRow};

use super::VatCorrectionHeader;
use super::{NBU_RATE, VAT_CORRECTION};
use engine::calendar::{NormCalendar, PaymentCount};
use engine::notice::{Notice, Notices};

use super::CarryMode;
use crate::model::rates::ua_date;
use crate::rules::{VatNotice, VatReturnNotice};
use crate::vat_return::domain::layers::Layer;
use crate::vat_return::domain::lines::{
    L9, L16, L16_1, L16_2, L17, L18, L19_1, L20_1, L20_2, L21, Line,
};
use crate::vat_return::queries::declaration::{self, Month, MonthInput, plain, round};
use crate::vat_return::queries::filed::{D2_FORMS, Filed, Revision, Source};

/// A calculation line: columns 4, 5, 6 for both columns of the form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VatCorrectionPlanLine")]
pub struct PlanLine {
    #[schemars(with = "String")]
    pub code: Line,
    pub label: String,
    pub base_before: Amount,
    pub base_after: Amount,
    pub base_diff: Amount,
    pub vat_before: Amount,
    pub vat_after: Amount,
    pub vat_diff: Amount,
}

/// The filed revision the calculation clarifies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VatCorrectionPlanFiled")]
pub struct PlanFiled {
    pub source: Source,
    pub file_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document: Option<Id>,
    pub filed_at: Date,
}

/// `vat.correctionPlan.get`: what to file for a period whose books changed after the filing.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VatCorrectionPlan")]
pub struct Plan {
    pub period: Period,
    pub date: Date,
    pub deadline: Date,
    /// `CORRECTION` is a clarifying calculation, `NEW` a «звітна нова» return before the deadline,
    /// `NONE` nothing to file.
    #[serde(serialize_with = "action_code")]
    #[schemars(with = "String", extend("enum" = <Action as engine::codes::CodeEnum>::CODES))]
    pub action: Action,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filed: Option<PlanFiled>,
    pub lines: Vec<PlanLine>,
    pub underpayment: Amount,
    pub overpayment: Amount,
    pub carry_diff: Amount,
    #[serde(serialize_with = "carry_code")]
    #[schemars(with = "String", extend("enum" = <CarryMode as engine::codes::CodeEnum>::CODES))]
    pub carry_mode: CarryMode,
    pub routed_amount: Amount,
    pub affected_periods: Vec<Period>,
    #[schemars(with = "rust_decimal::Decimal")]
    pub penalty_rate: Share,
    pub penalty: Amount,
    pub penalty_note: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interest_forecast: Option<Amount>,
    pub payment_shortfall: Amount,
    /// Line 18.2, the reference field: the liabilities of the period not paid on the day.
    pub unpaid_liabilities: Amount,
    /// Line 18.2: the reduction of the unpaid liabilities (positive).
    pub liability_reduction: Amount,
    /// The amount of п. 200¹.3 ПКУ on the day of the calculation (line 19.1, column 3).
    pub sea_amount: Amount,
    pub already_corrected: bool,
    pub basis: String,
    pub notes: Notices,
    /// The storno rows of Д2 (column 6 of the calculation).
    pub d2: Vec<Layer>,
    #[serde(skip)]
    pub corrected: Option<Month>,
}

/// What to file for the period.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
#[code_enum(closed)]
pub enum Action {
    /// A clarifying calculation (ст. 50 ПКУ).
    #[value(code = "CORRECTION")]
    Correction,
    /// A «звітна нова» return before the deadline (п. 50.1 ПКУ).
    #[value(code = "NEW")]
    New,
    /// Nothing to file.
    #[value(code = "NONE")]
    None,
}

fn action_code<S: serde::Serializer>(a: &Action, s: S) -> std::result::Result<S::Ok, S::Error> {
    s.serialize_str(a.code())
}

fn carry_code<S: serde::Serializer>(c: &CarryMode, s: S) -> std::result::Result<S::Ok, S::Error> {
    s.serialize_str(c.code())
}

fn none_plan(period: Period, date: Date, deadline: Date, note: Notice) -> Plan {
    Plan {
        period,
        date,
        deadline,
        action: Action::None,
        filed: None,
        lines: Vec::new(),
        underpayment: Amount::ZERO,
        overpayment: Amount::ZERO,
        carry_diff: Amount::ZERO,
        carry_mode: CarryMode::None,
        routed_amount: Amount::ZERO,
        affected_periods: Vec::new(),
        penalty_rate: Share::ZERO,
        penalty: Amount::ZERO,
        penalty_note: String::new(),
        interest_forecast: None,
        payment_shortfall: Amount::ZERO,
        unpaid_liabilities: Amount::ZERO,
        liability_reduction: Amount::ZERO,
        sea_amount: Amount::ZERO,
        already_corrected: false,
        basis: String::new(),
        notes: Notices::from(note),
        d2: Vec::new(),
        corrected: None,
    }
}

/// Recomputes the return lines from a filed revision with a different line 16.1 (the chain of
/// розд. VI п. 6): `(18, 20.2, 21)`. It uses the return's own chain of lines 16–21
/// ([`Totals::compute`]): the filed line 20.1 is the tax debt, and the filed line 20.2 is the
/// requested refund, limited to line 20 − 20.1 (`clamp`), so the limit is computed in one place.
fn rerun(rev: &Revision, r16_1: Amount) -> (Amount, Amount, Amount) {
    let filed = crate::vat_return::registers::settings::ReturnSettings {
        tax_debt: rev.vat(&L20_1),
        // The split of line 20.2 into 20.2.1 and 20.2.2 does not change 18, 20.2 and 21.
        refund_to_account: rev.vat(&L20_2),
        ..Default::default()
    };
    let t = crate::vat_return::queries::declaration::Totals::compute(
        rev.vat(&L9),
        rev.vat(&L17) - rev.vat(&L16),
        r16_1,
        rev.vat(&L16_2),
        rev.line(&L19_1).0,
        &filed,
        true,
    );
    (t.r18, t.r20_2, t.r21)
}

/// The penalty relief that applies, with its note: пп. 69.38 підрозд. 10 розд. XX ПКУ as of the
/// calculation day (the dated norm `tax_self_correction_relief`): «на період з 1 серпня 2023 року
/// до припинення або скасування воєнного стану … у разі самостійного виправлення». An error that
/// falls in a martial law period gives no relief by itself: п. 69.1 of the same підрозділ exempts
/// only a payer that could not fulfil the obligation in time, which is not automatic, and the
/// special norm for self-correction is пп. 69.38.
fn relief(ctx: &dyn engine::BoundedReads, date: Date) -> Result<Option<String>> {
    let on = engine::norms::keys::TAX_SELF_CORRECTION_RELIEF.in_force(ctx, date)?;
    if on {
        return Ok(Some("Штраф і пеня не нараховуються: самостійне виправлення помилок з 01.08.2023 до припинення воєнного стану (пп. 69.38 підрозд. 10 розд. XX ПКУ)".into()));
    }
    Ok(None)
}

/// VAT paid to the budget through a date (Dt 641 «ПДВ» Ct 30x / 31x).
fn paid(ctx: &dyn PostingReads, org: &Id, date: Date) -> Result<Amount> {
    crate::sea::paid_to_budget(ctx, org, date)
}

/// Line 18 of every filed return: `(period, liability, payment deadline)`, oldest first. The caller
/// picks the periods by the deadline.
fn filed_liabilities(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    cal: &NormCalendar,
    count: PaymentCount,
    filed: &Filed,
    declarations_only: bool,
) -> Result<Vec<(Period, Amount, Date)>> {
    let mut periods: Vec<Period> = filed.revisions.iter().map(|r| r.period).collect();
    periods.sort();
    periods.dedup();
    periods
        .into_iter()
        .filter_map(|p| {
            let rev = if declarations_only {
                filed
                    .of(p)
                    .into_iter()
                    .find(|r| r.source == Source::Declaration)
            } else {
                filed.latest(p)
            };
            rev.map(|r| {
                Ok((
                    p,
                    r.vat(&L18),
                    super::return_payment_deadline(ctx, org, cal, p, count)?,
                ))
            })
        })
        .collect()
}

/// Posted calculations other than `skip` dated through `date`: their underpayment and fine.
fn earlier_corrections(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    date: Date,
    skip: Option<AnyDocRef>,
) -> Result<Amount> {
    let mut sum = Amount::ZERO;
    for d in ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![VAT_CORRECTION.into()]),
        to: Some(date),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ..Default::default()
    })? {
        if Some(AnyDocRef(d.id)) == skip {
            continue;
        }
        let f = super::CorrectionFigures::F;
        // saturate: a figure of a saved correction not entered is zero
        let get = |id| Ok::<_, Error>(d.header.read(id)?.unwrap_or(Amount::ZERO));
        sum += get(f.underpayment)? + get(f.penalty)?;
    }
    Ok(sum)
}

/// The interest forecast (ПКУ пп. 129.1.3, п. 129.4 абз. 3): from the 91st calendar day after the
/// payment deadline through `date`, `base × NBU rate of the day × share / days of the year`
/// («(перевірити)» the divisor 365 / 366 in a leap year). `Err` says why the forecast is not
/// computed, as a note to the accountant.
fn interest(
    ctx: &dyn engine::BoundedReads,
    due: Date,
    date: Date,
    base: Amount,
) -> Result<std::result::Result<Amount, &'static str>> {
    if !base.is_positive() {
        return Ok(Ok(Amount::ZERO));
    }
    // Reads the norms as of the calculation day, without a fallback (their history is in the
    // module's data file). Before 01.01.2017 (Закон № 1797-VIII) interest on a self-correction
    // followed a different rule: the norms are not in force, so the interest is not computed.
    let (Some(days), Some(share)) = (
        super::INTEREST_DAYS.on(ctx, date)?,
        super::INTEREST_SHARE.on(ctx, date)?,
    ) else {
        return Ok(Err(super::INTEREST_BEFORE_2017));
    };
    let mut d = due + Duration::days(days.get() + 1);
    let mut total = Exact::default();
    while d <= date {
        // The NBU discount rate of the day, a fraction per annum; a stored value that is not a
        // number is an error.
        let Some(rate) = NBU_RATE.on(ctx, d)? else {
            return Ok(Err(
                "Прогноз пені не розраховано: не задано облікову ставку НБУ (норма «Облікова ставка НБУ»)",
            ));
        };
        let year_days: i64 = if kernel::dates::is_leap_year(d.year()) {
            366
        } else {
            365
        };
        let daily = (Exact::from(base) * rate * Exact::new(share.value()))
            .checked_div(Exact::new(year_days.into()))
            // saturate: a year of zero days does not occur; zero penalty otherwise
            .unwrap_or_default();
        total += daily;
        d += Duration::days(1);
    }
    Ok(Ok(total.round(Rounding::Kopeck)))
}

/// The plan of the calculation of `period` on `date`. `doc` is the calculation being saved: it
/// supplies its п. 200¹.3 ПКУ amount and line 18.2 reduction, and does not count among the
/// «earlier» calculations.
pub fn plan(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    period: Period,
    date: Date,
    doc: Option<&Document>,
) -> Result<Plan> {
    let filed = Filed::load(ctx, org, doc.map(|d| AnyDocRef(d.id)))?;
    let cal = NormCalendar::load(ctx)?;
    // Counts the days of payment from the unmoved deadline unless the policy says otherwise.
    let count = PaymentCount::of_policy(&ctx.policy(org, date)?)?;
    let deadline = super::return_filing_deadline(ctx, org, &cal, period)?;
    let Some(rev) = filed.latest(period).cloned() else {
        return Ok(none_plan(
            period,
            date,
            deadline,
            Notice::new(
                VatReturnNotice::CorrectionReturnNotFiled,
                format!("Декларацію з ПДВ за {} не подано", period.label_ua()),
            ),
        ));
    };
    let sea_amount = match doc {
        Some(d) => d
            .header
            .read(VatCorrectionHeader::F.sea_amount)?
            .filter(|a| a.is_positive()),
        None => None,
    };
    let corrected = declaration::month(
        ctx,
        org,
        period,
        &filed,
        &MonthInput {
            sea_amount,
            sea_day: Some(date),
            r16_2: Some(rev.vat(&L16_2)),
            clamp: true,
            sea_closed: None,
        },
    )?;
    let after = declaration::lines_of(&corrected.figures, &corrected.totals);
    let mut lines = Vec::new();
    for l in &after {
        let Ok(code) = Line::parse(&l.code) else {
            continue;
        };
        let (b, v) = rev.line(&code);
        let base_after = if l.tag_base.is_some() {
            l.base
        } else {
            Amount::ZERO
        };
        lines.push(PlanLine {
            code,
            label: l.label.clone(),
            base_before: b,
            base_after,
            base_diff: base_after - b,
            vat_before: v,
            vat_after: l.vat,
            vat_diff: l.vat - v,
        });
    }
    let diff = |code: &Line| {
        lines
            .iter()
            .find(|l| l.code == *code)
            .map(|l| l.vat_diff)
            // saturate: a line the correction does not change is zero
            .unwrap_or(Amount::ZERO)
    };
    let d18 = diff(&L18);
    let d21 = diff(&L21);
    let underpayment = d18.max_of(Amount::ZERO);
    let overpayment = (-d18).max_of(Amount::ZERO);
    // The chain of the next filed periods (розд. VI п. 5–6).
    let mut affected = Vec::new();
    let mut carry = d21;
    let mut q = period.next();
    while !carry.is_zero() {
        let Some(rq) = filed.for_carry(q) else {
            break;
        };
        let (r18, r20_2, r21) = rerun(rq, rq.vat(&L16_1) + carry);
        if r18 != rq.vat(&L18) || r20_2 != rq.vat(&L20_2) {
            affected.push(q);
            carry = r21 - rq.vat(&L21);
            q = q.next();
        } else {
            break;
        }
    }
    let carry_mode = if !affected.is_empty() {
        CarryMode::Chain
    } else if !d21.is_zero() {
        CarryMode::Routed
    } else {
        CarryMode::None
    };
    // The fine and its relief.
    let relief = relief(ctx, date)?;
    let rate = engine::norms::keys::TAX_SELF_CORRECTION_PENALTY_RATE.on(ctx, date)?;
    let (penalty_rate, penalty, penalty_note) = match (&relief, underpayment.is_positive()) {
        (Some(note), true) => (Share::ZERO, Amount::ZERO, note.clone()),
        // The fine to the kopeck, line 18.1 in whole hryvnias (п. 4 розд. III Порядку № 21).
        (None, true) => (
            rate,
            round(underpayment.part(rate, Rounding::Kopeck)),
            format!(
                "Штраф {} % суми недоплати (п. 50.1 ПКУ пп. «а»): сплатити до подання уточнюючого розрахунку",
                rate.percent_value().normalize()
            ),
        ),
        (_, false) => (
            Share::ZERO,
            Amount::ZERO,
            "Податкові зобов'язання не занижено: штраф не нараховується".into(),
        ),
    };
    let interest_forecast = if relief.is_some() {
        Ok(Amount::ZERO)
    } else {
        let due = super::return_payment_deadline(ctx, org, &cal, period, count)?;
        interest(ctx, due, date, underpayment + penalty)?
    };
    // Payment before the filing (п. 50.1 пп. «а»), an estimate.
    let liabilities = filed_liabilities(ctx, org, &cal, count, &filed, false)?;
    let paid_total = paid(ctx, org, date)?;
    // The returns as filed; the calculations filed since are counted by their underpayment.
    let due: Amount = filed_liabilities(ctx, org, &cal, count, &filed, true)?
        .iter()
        .filter(|(_, _, deadline)| *deadline <= date)
        .map(|(_, l, _)| *l)
        .sum();
    let earlier = earlier_corrections(ctx, org, date, doc.map(|d| AnyDocRef(d.id)))?;
    let free = paid_total - due - earlier;
    let payment_shortfall =
        (underpayment + penalty - free.max_of(Amount::ZERO)).max_of(Amount::ZERO);
    // Line 18.2: the unpaid liabilities of the period, payments covering the oldest first.
    let mut unpaid_liabilities = Amount::ZERO;
    let mut liability_reduction = Amount::ZERO;
    if d18.is_negative() {
        let mut rest = paid_total;
        for (p, l, _) in &liabilities {
            let covered = l.min_of(rest.max_of(Amount::ZERO));
            rest -= covered;
            if *p == period {
                unpaid_liabilities = *l - covered;
            }
        }
        liability_reduction = (-d18).min_of(unpaid_liabilities);
        if let Some(d) = doc
            && let Some(asked) = d.header.read(VatCorrectionHeader::F.liability_reduction)?
            && asked.is_positive()
        {
            liability_reduction = liability_reduction.min_of(asked);
        }
    }
    let action = if date <= deadline {
        Action::New
    } else if lines
        .iter()
        .all(|l| l.base_diff.is_zero() && l.vat_diff.is_zero())
    {
        Action::None
    } else {
        Action::Correction
    };
    let already_corrected = rev.source == Source::Correction;
    let basis = rev.describe(ctx)?;
    // Д2: the storno rows of the layers
    let filed_rows = crate::vat_return::domain::tables::merge(
        filed
            .annexes_of(period, D2_FORMS, false)
            .into_iter()
            .flat_map(|f| {
                crate::vat_return::domain::tables::table_rows(
                    f,
                    crate::vat_return::domain::layers::D2_TABLE,
                )
            }),
    );
    let corrected_rows: Vec<crate::vat_return::domain::tables::TableRow> =
        corrected.layers.iter().map(Layer::row).collect();
    let d2: Vec<Layer> = crate::vat_return::domain::tables::storno(&filed_rows, &corrected_rows)
        .iter()
        .filter_map(Layer::from_row)
        .collect();
    let mut notes = Notices::default();
    if action == Action::New {
        notes.put(Notice::new(
            VatReturnNotice::CorrectionByNewReturn,
            format!(
                "До граничного строку подання ({}) помилку виправляють звітною новою декларацією, без штрафу (п. 50.1 ПКУ)",
                ua_date(deadline)
            ),
        ));
    }
    if carry_mode == CarryMode::Chain {
        let names: Vec<String> = affected.iter().map(|p| p.label_ua()).collect();
        notes.put(Notice::new(
            VatReturnNotice::CorrectionChain,
            format!(
                "Зміна рядка 21 впливає на рядок 18 або 20.2 наступних періодів: потрібні уточнюючі розрахунки за {} (розд. VI п. 6 Порядку № 21)",
                names.join(", ")
            ),
        ));
    }
    if carry_mode == CarryMode::Routed {
        notes.put(Notice::new(
            VatReturnNotice::CorrectionRouted,
            format!(
                "Різниця рядка 21 ({}) включається до рядка 16.2 декларації за {} (розд. VI п. 5 Порядку № 21)",
                plain(d21),
                Period::of(date).label_ua()
            ),
        ));
    }
    if payment_shortfall.is_positive() {
        notes.put(Notice::new(
            VatNotice::CorrectionPaymentShortfall,
            shortfall_text(payment_shortfall),
        ));
    }
    // Not computed: the note says why.
    let interest_forecast = match interest_forecast {
        Ok(amount) => Some(amount),
        Err(why) => {
            notes.put(Notice::new(
                VatReturnNotice::CorrectionInterestNotComputed,
                why,
            ));
            None
        }
    };
    Ok(Plan {
        period,
        date,
        deadline,
        action,
        filed: Some(PlanFiled {
            source: rev.source,
            file_name: rev.submission.file_name.clone(),
            document: rev.document,
            filed_at: rev.submission.d_fill,
        }),
        lines,
        underpayment,
        overpayment,
        carry_diff: d21,
        carry_mode,
        routed_amount: if carry_mode == CarryMode::Routed {
            d21
        } else {
            Amount::ZERO
        },
        affected_periods: affected,
        penalty_rate,
        penalty,
        penalty_note,
        interest_forecast,
        payment_shortfall,
        unpaid_liabilities,
        liability_reduction,
        sea_amount: corrected.totals.sea,
        already_corrected,
        basis,
        notes,
        d2,
        corrected: Some(corrected),
    })
}

pub(super) fn shortfall_text(a: Amount) -> String {
    format!(
        "Перед поданням уточнюючого розрахунку сплатіть суму недоплати і штраф (п. 50.1 ПКУ): не сплачено {}",
        crate::model::rates::money(a).replace('\u{a0}', " ")
    )
}
