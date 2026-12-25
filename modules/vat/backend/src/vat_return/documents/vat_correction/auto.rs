//! The clarifying calculation that the program drafts by itself. This happens when a run of
//! «Сформувати ПН» posts a tax invoice into a month whose return is already filed, because the
//! first event moved into that month (a payment entered after the tax invoice of a later shipment),
//! so the month's books no longer match the filed return.
//!
//! **Basis.** ПКУ п. 50.1 абз. 1: a payer that finds an error in a filed return «зобов'язаний
//! надіслати уточнюючий розрахунок». For VAT only the calculation of абз. 5 applies (пп. «а»: the
//! underpayment and the fine are paid before it is filed; Порядок № 21 розд. VI п. 1), so the
//! пп. «б» option (5 % in a later return) is not offered. Before the return's deadline, the error
//! is corrected by a «звітна нова» return without a fine (п. 50.1), so no calculation is needed
//! then.
//!
//! **What it does.** For each such month after the run (only a run that posts: drafts of tax
//! invoices do not change the books):
//! * if the calculation plan on the working date ([`super::plan`]) says `CORRECTION`, an unexported
//!   draft of the month is saved again (its lines are recomputed), or else a new draft dated the
//!   working date is saved; the accountant checks it, pays and posts it;
//! * if the plan says `NEW`, there is only a warning: file a «звітна нова» return before the
//!   deadline;
//! * if the books still match the filed return, nothing happens.
//!
//! The warning names the filed file, the changed lines (filed → books) and the draft with its
//! underpayment and fine.

use engine::prelude::*;
use engine::typed::TypedRow;

use super::plan::{Action, Plan, PlanLine};
use super::{VAT_CORRECTION, VatCorrectionHeader, exported, plan};
use crate::model::rates::{money, ua_date};
use crate::rules::VatNotice;
use crate::vat_return::queries::filed::Filed;
use engine::notice::Notice;

/// What [`draft_for`] did for the months of a run: the drafts saved and the warnings.
#[derive(Debug, Default)]
pub struct Drafted {
    /// The saved calculation drafts.
    pub documents: Vec<Id>,
    /// The filed months the run changed (`VatNotice::FiledDiffers`).
    pub warnings: Vec<Notice>,
}

/// Formats a return line in whole hryvnias with plain spaces («1 000», «-1 000»), as the form shows
/// it (п. 4 розд. III Порядку № 21).
pub fn whole(a: Amount) -> String {
    let full = money(crate::vat_return::queries::declaration::round(a)).replace('\u{a0}', " ");
    let number = match full.strip_suffix(" грн") {
        Some(n) => n,
        None => full.as_str(),
    };
    match number.strip_suffix(",00") {
        Some(n) => n.to_string(),
        None => number.to_string(),
    }
}

/// How many changed lines the warning names (the plan and the draft show all of them).
const LINES_SHOWN: usize = 6;

/// The plan's changed lines, as `р. 1.1: подано 1 000, за даними 3 000` (VAT, or the base when only
/// the base changed).
pub fn changed_lines(lines: &[PlanLine]) -> String {
    let changed: Vec<String> = lines
        .iter()
        .filter(|l| !l.vat_diff.is_zero() || !l.base_diff.is_zero())
        .map(|l| {
            if l.vat_diff.is_zero() {
                format!(
                    "р. {} (обсяг): подано {}, за даними {}",
                    l.code,
                    whole(l.base_before),
                    whole(l.base_after)
                )
            } else {
                format!(
                    "р. {}: подано {}, за даними {}",
                    l.code,
                    whole(l.vat_before),
                    whole(l.vat_after)
                )
            }
        })
        .collect();
    let more = changed.len().saturating_sub(LINES_SHOWN);
    let mut text = changed
        .into_iter()
        .take(LINES_SHOWN)
        .collect::<Vec<_>>()
        .join("; ");
    if more > 0 {
        text.push_str(&format!("; ще {more} рядк. — у чернетці"));
    }
    text
}

/// The newest unexported draft of the calculation for `period`.
fn open_draft(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<Option<Document>> {
    let mut drafts: Vec<Document> = Vec::new();
    for d in ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![VAT_CORRECTION.into()]),
        status: Some(DocStatus::Draft),
        include_deleted: Some(false),
        ..Default::default()
    })? {
        let of_period = d.header.read(VatCorrectionHeader::F.period)? == Some(period);
        if of_period && exported(ctx, &d.id)?.is_none() {
            drafts.push(d);
        }
    }
    drafts.sort_by_key(|d| (d.date, d.seq));
    Ok(drafts.pop())
}

/// The plan's fine as text for the warning.
fn penalty_text(p: &Plan) -> String {
    if p.penalty.is_positive() {
        format!(
            "штраф {} ({} %, п. 50.1 ПКУ пп. «а»)",
            money(p.penalty).replace('\u{a0}', " "),
            p.penalty_rate.percent_value().normalize()
        )
    } else {
        // The пп. 69.38 relief is taken as of the calculation day (the plan's note states it).
        "штраф і пеня не нараховуються (пп. 69.38 підрозд. 10 розд. XX ПКУ)".to_string()
    }
}

/// Drafts the clarifying calculations of the filed months among `periods` whose books differ
/// from the filed return after the run (see the module doc).
pub fn draft_for(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    periods: &std::collections::BTreeSet<Period>,
) -> Result<Drafted> {
    let mut out = Drafted::default();
    let today = ctx.today();
    let filed = Filed::load(&ctx.read(), org, None)?;
    for period in periods.iter().copied() {
        // A calculation covers a month earlier than the one it is filed in.
        if period >= Period::of(today) {
            continue;
        }
        let Some(rev) = filed.latest(period) else {
            continue;
        };
        let filed_on = ua_date(rev.submission.d_fill);
        let p = plan(&ctx.read(), org, period, today, None)?;
        let changed = changed_lines(&p.lines);
        match p.action {
            Action::None => continue,
            Action::New => {
                out.warnings.push(Notice::new(VatNotice::FiledDiffers, format!(
                    "Декларацію з ПДВ за {} подано {filed_on}, а складені документи змінили її показники: {changed}. До граничного строку подання ({}) подайте звітну нову декларацію, без штрафу (п. 50.1 ПКУ)",
                    period.label_ua(),
                    ua_date(p.deadline)
                )));
                continue;
            }
            Action::Correction => {}
        }
        let existing = open_draft(&ctx.read(), org, period)?;
        let refreshed = existing.is_some();
        let mut doc = match existing {
            // Recomputes the lines ([`super::fill_plan`], the form's «Заповнити»).
            Some(d) => d,
            None => {
                let mut d = Document::new(VAT_CORRECTION, *org, today);
                crate::invoices::documents::rows::set(
                    &mut d.header,
                    VatCorrectionHeader::F.period,
                    period,
                );
                d.comment = format!(
                    "Складено програмою: показники {} відрізняються від поданих {filed_on}",
                    period.label_ua()
                );
                d
            }
        };
        super::fill_plan(&ctx.read(), &mut doc)?;
        let saved = ctx.save_document(doc, false)?;
        let what = if refreshed {
            "Оновлено чернетку уточнюючого розрахунку"
        } else {
            "Складено чернетку уточнюючого розрахунку"
        };
        let sum = if p.underpayment.is_positive() {
            format!(
                "недоплата {}, {}; недоплату і штраф сплатіть до подання",
                money(p.underpayment).replace('\u{a0}', " "),
                penalty_text(&p)
            )
        } else if p.overpayment.is_positive() {
            format!(
                "зменшення р. 18 на {}",
                money(p.overpayment).replace('\u{a0}', " ")
            )
        } else {
            "р. 18 не змінився".to_string()
        };
        out.warnings.push(Notice::new(VatNotice::FiledDiffers, format!(
            "Декларацію з ПДВ за {} подано {filed_on}, а складені документи змінили її показники: {changed}. {what} {} від {}: {sum}. Перевірте і проведіть його (п. 50.1 ПКУ)",
            period.label_ua(),
            saved.number,
            ua_date(saved.date)
        )));
        out.documents.push(saved.id);
    }
    Ok(out)
}

/// The policy options that change the figures of a return (which lines a period shows), with their
/// names in the policy. A change dated into a filed month changes what was filed.
fn figure_options(policy: &AccountingPolicy) -> Result<[(&'static str, String); 6]> {
    let p = crate::model::policy::VatPolicy::from_policy(policy)?;
    Ok([
        ("Дата РК на знижку", format!("{:?}", p.price_decrease_date)),
        (
            "ПДВ на послуги нерезидента в платника єдиного податку",
            format!("{:?}", p.nonresident_services),
        ),
        (
            "Повернення постачальнику за ПН, складеною понад 1095 днів тому",
            format!("{:?}", p.return_past_term),
        ),
        (
            "Повернення передоплати за ПН, складеною понад 1095 днів тому",
            format!("{:?}", p.refund_past_term),
        ),
        (
            "ПЗ за п. 198.5 ПКУ до реєстрації ПН",
            format!("{:?}", p.compensating_timing()),
        ),
        (
            "Списання боргу постачальникові, ПДВ з якого був у кредиті",
            format!("{:?}", p.payable_write_off),
        ),
    ])
}

/// The `policy.set` warning: the new policy version, in force from `valid_from`, changes an option
/// that affects the figures of a return, and returns for months from `valid_from` are already
/// filed. Under ПКУ п. 50.1, a filed return changes only by a clarifying calculation. The program
/// does not change what was filed, and the closing control shows the difference; the accountant
/// either dates the change after the last filed month or files the calculation.
pub fn policy_change_warning(
    ctx: &dyn PostingReads,
    org: &Id,
    valid_from: Date,
    policy: &AccountingPolicy,
) -> Result<Option<String>> {
    let before = figure_options(&ctx.policy(org, valid_from)?)?;
    let after = figure_options(policy)?;
    let changed: Vec<String> = before
        .iter()
        .zip(after.iter())
        .filter(|(b, a)| b.1 != a.1)
        .map(|(b, _)| format!("«{}»", b.0))
        .collect();
    if changed.is_empty() {
        return Ok(None);
    }
    let filed = Filed::load(ctx, org, None)?;
    let from = Period::of(valid_from);
    let mut months: Vec<Period> = filed
        .revisions
        .iter()
        .map(|r| r.period)
        .filter(|p| *p >= from)
        .collect();
    months.sort();
    months.dedup();
    let Some(last) = months.last().copied() else {
        return Ok(None);
    };
    let names: Vec<String> = months.iter().map(|p| p.label_ua()).collect();
    Ok(Some(format!(
        "Змінено {} з {}, а декларації з ПДВ за {} уже подано: нове значення перерахує показники поданих місяців. Програма поданого не виправляє — розбіжність покаже «Контроль ПДВ» під час закриття місяця і декларація. Щоб подане лишилося таким, як подано, вкажіть дату дії з {}; інакше за кожен такий місяць потрібен уточнюючий розрахунок (п. 50.1 ПКУ)",
        changed.join(", "),
        ua_date(valid_from),
        names.join(", "),
        ua_date(last.next().first_day())
    )))
}
