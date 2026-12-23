//! The rules of the special events of the sales side:
//!
//! * `vat.min_base_respected`: a supply below the purchase price has its liability on the
//!   difference (an expense on 949, the calculator `trade.min_base` of the trade module), and that
//!   difference has its tax invoice of type 15 (ПКУ п. 188.1 абз. 2: the base «не може бути нижче
//!   ціни придбання»; Порядок № 1307, тип 15). The coverage part (Т6) is judged here; the bound
//!   itself (Т4: the base is not below the purchase price) belongs to the calculator of the owner
//!   of the prices, `mod-trade`;
//! * `vat.compensating_liabilities`: a purchase used outside the taxable supplies has its
//!   compensating liabilities and their consolidated tax invoice. The events of п. 198.5 «а» (type
//!   08 code 1), ст. 199 (type 08 code 2) and the conditional supplies of п. 198.5 «б»–«г»
//!   (type 13) are covered by their tax invoices (Т6), and the posting of an incoming tax invoice with
//!   its compensating liabilities is still what a repost on the current data gives (Т10: the share
//!   of ст. 199 of the previous year or the use of the purchase may have changed after it was
//!   posted). The rule warns in an open month and **blocks the closing** of the month, where the
//!   closing step `vat.control` makes its findings errors ([`BLOCK_AT_CLOSING`]). The reason: the
//!   consolidated tax invoice is drawn up «не пізніше останнього дня звітного (податкового)
//!   періоду» (Порядок № 1307 п. 11) and the return of the month takes line 4.1 from it, so a month
//!   closed without it keeps a wrong return, and its period lock no longer lets the invoice be
//!   dated in the month;
//! * `vat.share_recalculated`: a year with the purchases of ст. 199 ПКУ has its annual
//!   recalculation of the share (п. 199.4) and its adjustments in December. The result belongs to
//!   the return of the last period of the year (п. 199.5), so the closing of December is blocked
//!   without them, for the same reason.

use engine::invariants::{CoverageByDeadline, Deadline, DocRecompute, Event, Uncovered, Window};
use engine::prelude::*;
use engine::typed::AnyDocRef;
use engine::{
    Area, Basis, CheckCtx, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

use super::coverage::{PKU, special};
use crate::invoices::documents::{INCOMING, TAX_INVOICE};
use crate::invoices::queries::first_event::SpecialKind;

pub const MIN_BASE_RESPECTED: &str = "vat.min_base_respected";
pub const COMPENSATING_LIABILITIES: &str = "vat.compensating_liabilities";

fn message(u: &Uncovered<'_>) -> String {
    u.event.label.clone()
}

fn uncovered(_: &CheckCtx<'_>, _: &Id, _: &Event, _: chrono::NaiveDate) -> Result<Decimal> {
    Ok(Decimal::ZERO)
}

/// A warning without escalation (`Cl·Warn`).
fn warn_only(mut f: Finding, _u: &Uncovered<'_>) -> Finding {
    f.deadline = None;
    f
}

fn min_base_events(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<Event>> {
    // Liquidating a fixed asset (п. 189.9 ПКУ) is also a supply «за звичайними цінами», with its
    // own tax invoice of type 05.
    special::events(
        ctx,
        org,
        area,
        &[SpecialKind::MinBase, SpecialKind::AssetLiquidation],
    )
}

fn min_base_meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(PKU, "п. 188.1 абз. 2", 2026, 11, 1))
        .also(Basis::new(
            "Порядок заповнення податкової накладної (наказ Мінфіну № 1307)",
            "тип 15",
        ))
        .area("vat")
        .level(Level::L3)
        .gate(Gate::Close)
        .outcome(Outcome::Warn)
        .since("0.8.0")
        .cost(engine::Cost::PerOrgPeriod)
        .legal_paths(&[TAX_INVOICE])
}

/// `vat.min_base_respected` (the coverage part, Т6).
pub const MIN_BASE_RESPECTED_RULE: CoverageByDeadline = CoverageByDeadline::new(
    MIN_BASE_RESPECTED,
    "Постачання нижче ціни придбання має ПЗ на різницю і ПН типу 15",
    "ПКУ п. 188.1 абз. 2 (база не нижче ціни придбання); Порядок № 1307 (тип 15, перевірити)",
    min_base_events,
    uncovered,
    Deadline::Own,
)
.message(message)
.cause("Податкові зобов'язання за п. 188.1 ПКУ нараховано, ПН немає")
.fix("Сформуйте податкові накладні (ПДВ → «Сформувати ПН»)")
.finish(warn_only)
.meta(min_base_meta);

fn compensating_events(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<Event>> {
    special::events(
        ctx,
        org,
        area,
        &[
            SpecialKind::Conditional,
            SpecialKind::ExemptUse,
            SpecialKind::NotObjectUse,
            SpecialKind::PartialUse,
            SpecialKind::ExemptUse,
        ],
    )
}

/// The coverage part of `vat.compensating_liabilities`.
const COMPENSATING_COVERAGE: CoverageByDeadline = CoverageByDeadline::new(
    COMPENSATING_LIABILITIES,
    "ПЗ за п. 198.5, 199.1 ПКУ нараховано і на них складено зведену ПН",
    "ПКУ п. 198.5, 199.1–199.4",
    compensating_events,
    uncovered,
    Deadline::Own,
)
.message(message)
.cause("Податкові зобов'язання за п. 198.5, 199.1 ПКУ нараховано, зведеної ПН немає: вона складається не пізніше останнього дня місяця (п. 11 Порядку № 1307), а декларація бере р. 4.1 з неї. Після закриття місяця дата заборони не дасть її скласти")
.fix("Сформуйте податкові накладні за місяць (ПДВ → «Реєстр ПН» → «Сформувати ПН за період», Ins) і закрийте місяць знову")
.finish(warn_only);

fn recompute_message(u: &engine::invariants::Unstable<'_>) -> String {
    match u.failure {
        Some(e) => format!(
            "{}: перепроведення в режимі перегляду завершується помилкою: {e}",
            u.title
        ),
        None => format!(
            "{}: податкові зобов'язання за п. 198.5, 199.1 ПКУ чи податковий кредит застаріли — перепроведення на поточних даних дає інші проводки",
            u.title
        ),
    }
}

/// The recompute part of `vat.compensating_liabilities`: the incoming tax invoices repost into
/// their rows (the share of ст. 199 of the previous year is read at the posting).
const COMPENSATING_RECOMPUTE: DocRecompute = DocRecompute::of(
    COMPENSATING_LIABILITIES,
    "ПЗ за п. 198.5, 199.1 ПКУ нараховано і на них складено зведену ПН",
    "ПКУ п. 198.5, 199.1–199.4",
    &[INCOMING],
)
.sources(&["primary"])
.window(Window::LastMonth)
.message(recompute_message)
.cause("Після проведення документа змінилися дані, від яких залежать ПЗ за п. 198.5, 199.1 ПКУ (частка оподатковуваних операцій попереднього року, використання придбання) або перша подія на його дату")
.fix("Перепроведіть документ");

/// `vat.compensating_liabilities`: the coverage (Т6) and the recompute (Т10) of one rule.
pub struct CompensatingLiabilities;

impl Invariant for CompensatingLiabilities {
    fn code(&self) -> &str {
        COMPENSATING_LIABILITIES
    }

    fn label(&self) -> &str {
        COMPENSATING_COVERAGE.label
    }

    fn norm(&self) -> &str {
        "ПКУ п. 198.5 (ПЗ, зведена ПН типу 13 / 08 код 1), п. 199.1–199.3 (частка оподатковуваних операцій, зведена ПН типу 08 код 2); Порядок № 1307 п. 11 (зведена ПН — не пізніше останнього дня місяця)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        // The recompute part reposts in a dry run: «Перевірка обліку» runs the rule only with the
        // recalculation.
        COMPENSATING_RECOMPUTE
            .recalculating(RuleMeta::of(self))
            .norm(Basis::verified(PKU, "п. 198.5", 2026, 11, 1))
            .also(Basis::verified(PKU, "п. 199.1", 2026, 11, 1))
            .also(Basis::new(PKU, "п. 199.3, 199.4"))
            .also(Basis::new(
                "Порядок заповнення податкової накладної (наказ Мінфіну № 1307)",
                "п. 11",
            ))
            .area("vat")
            .level(Level::L3)
            .gate(Gate::Close)
            // A warning in an open month (the consolidated invoice is drawn up on its last day);
            // the closing step `vat.control` makes it an error of the month it closes
            // ([`BLOCK_AT_CLOSING`]).
            .outcome(Outcome::Warn)
            .since("0.8.0")
            .cost(engine::Cost::PerOrgPeriod)
            .legal_paths(&[TAX_INVOICE, INCOMING])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        COMPENSATING_COVERAGE.check_state(ctx, org, area, out)?;
        COMPENSATING_RECOMPUTE.check_state(ctx, org, area, out)
    }
}

pub const SHARE_RECALCULATED: &str = "vat.share_recalculated";

/// Rules whose findings block the closing of the month that the step `vat.control` closes, while in
/// an open month they are only warnings of the integrity check. What must be dated in the month
/// (the consolidated tax invoice, Порядок № 1307 п. 11; the annual recalculation and its
/// adjustments, п. 199.4, 199.5 ПКУ) cannot be made after its period lock. The registration in ЄРПН
/// is not listed here: it runs into the next month (п. 201.10 ПКУ).
pub const BLOCK_AT_CLOSING: &[&str] = &[COMPENSATING_LIABILITIES, SHARE_RECALCULATED];

/// `vat.share_recalculated`: closing December of a year with purchases under ст. 199 ПКУ
/// (`vat_events` `PARTIAL_USE`) requires the posted «Річний перерахунок частки ПДВ (п. 199.4)»
/// dated in December and its adjustments to the consolidated tax invoices (п. 199.4, 199.5 ПКУ; т.
/// 2 Д5). Both are dated in December, so they cannot be made once December is closed. A payer that
/// is not a VAT payer on 31 December is not judged.
pub struct ShareRecalculated;

impl Invariant for ShareRecalculated {
    fn code(&self) -> &str {
        SHARE_RECALCULATED
    }

    fn label(&self) -> &str {
        "Річний перерахунок частки ПДВ проведено в грудні"
    }

    fn norm(&self) -> &str {
        "ПКУ п. 199.4 (перерахунок частки за підсумками календарного року), п. 199.5 (результат — у декларації за останній період року); наказ Мінфіну № 21 у ред. № 400, додаток 5 (т. 2)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(PKU, "п. 199.4", 2026, 11, 1))
            .also(Basis::verified(PKU, "п. 199.5", 2026, 11, 1))
            .area("vat")
            .level(Level::L3)
            .gate(Gate::Close)
            // The step `vat.control` makes this an error when closing December
            // ([`BLOCK_AT_CLOSING`]).
            .outcome(Outcome::Warn)
            .since("0.9.0")
            .cost(engine::Cost::PerOrgPeriod)
            .legal_paths(&[crate::vat_return::share_recalc::SHARE_RECALC])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        use crate::vat_return::share_recalc as recalc;
        let read = &ctx.read;
        for period in super::months(ctx, org, area)? {
            if period.month() != 12 {
                continue;
            }
            let (year, last) = (period.year_of(), period.last_day());
            if !read.is_vat_payer(org, last)? || !recalc::has_partial_use(read, org, year)? {
                continue;
            }
            let posted = recalc::posted_in(read, org, period.first_day(), last)?;
            let Some(doc) = posted.first() else {
                out.push(
                    Finding::new(format!(
                        "У {year} році є придбання «Частково в оподатковуваних операціях» (ст. 199 ПКУ), а «Річний перерахунок частки ПДВ (п. 199.4)» за {year} рік не проведено: його результат відображається в декларації за грудень (п. 199.5 ПКУ, т. 2 додатка 5)"
                    ))
                    .org(*org)
                    .at(last)
                    .key(json!({"year": year, "missing": "recalculation"}))
                    .cause("Перерахунок датується груднем; після закриття грудня дата заборони не дасть його провести")
                    .fix(format!(
                        "Створіть і проведіть «ПДВ → Річні перерахунки частки ПДВ» датою 31.12.{year}, потім «Реєстр ПН» → «Сформувати ПН за період» за грудень (розрахунки коригування до зведених ПН) і закрийте грудень знову"
                    )),
                );
                continue;
            };
            let mut done = Vec::new();
            for d in recalc::adjustments_of(read, org, &AnyDocRef(doc.id))? {
                if d.is_posted() {
                    done.extend(recalc::adjusted_invoice(&d)?);
                }
            }
            let missing = doc
                .table_draft(recalc::RECALC_ROWS)
                // saturate(body_rule): a damaged document is the finding of `engine.body_matches_structure` with its field
                .value
                .iter()
                // saturate: a row without a change of VAT changes nothing
                .filter(|r| !r.vat_delta.unwrap_or(Amount::ZERO).is_zero())
                .filter_map(|r| r.tax_invoice.map(|t| t.id()))
                .filter(|id| !done.contains(id))
                .count();
            if missing > 0 {
                out.push(
                    Finding::new(format!(
                        "Перерахунок частки {} від {}: розрахунки коригування до зведених ПН ({missing}) не складено або не проведено — без них р. 4.1.1–4.3.1 і т. 2 додатка 5 декларації за грудень неповні (п. 199.5 ПКУ)",
                        doc.number,
                        crate::model::rates::ua_date(doc.date)
                    ))
                    .org(*org)
                    .at(last)
                    .key(json!({"year": year, "missing": "adjustments"}))
                    .link(engine::Link::Document { id: doc.id })
                    .cause("Розрахунки коригування перерахунку датуються датою перерахунку; після закриття грудня їх не скласти")
                    .fix("«Реєстр ПН» → «Сформувати ПН за період» за грудень і закрийте грудень знову"),
                );
            }
        }
        Ok(())
    }
}
