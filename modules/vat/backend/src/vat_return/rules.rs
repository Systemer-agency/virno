//! `vat.declaration_matches_ledger` (state rule of the reporting, level L4, template Т9): the VAT
//! return of a month agrees with the turnovers of 641 «Розрахунки за податками» (subconto «Податок»
//! = ПДВ) of the month:
//!
//! * the tax liabilities of the return before rounding (the leaf lines summed into line 9: 1.1–1.3,
//!   4.x, 6.x, 7.1) = the entries of 641 (ПДВ) whose role is «податкові зобов'язання» or
//!   «коригування зобов'язань поточного періоду», declared in the month (stage 2:
//!   `engine::vat::role`): Кт 641 of the documents of the first events, Дт 641 Кт 643 of the
//!   registered decreasing adjustments (in the month they are declared), the liability of a tax
//!   invoice of type 14 Дт 644 Кт 641;
//! * the tax credit of the return before rounding (the leaf lines of line 17 without the carry of
//!   line 16: 10.1–10.3, 11.x, 13.x, 14, 15) = the entries of 641 (ПДВ) whose role is «податковий
//!   кредит» or «коригування кредиту поточного періоду», declared in the month: Кт 644 of the tax
//!   invoices (type 14: in the month it was drawn up when registered in time), Кт 377 of the
//!   customs declarations, Кт 372 of an advance report (ПКУ пп. «а», «б» п. 201.11), line 15 Дт 644
//!   Кт 641 of the accountant's statement on the last day of the month (the calculator
//!   [`crate::calculators::vat_line15`]).
//!
//! The payment and the refund of VAT, a fine, an offset between taxes, a technical transfer between
//! 643 / 644 and 641, a correction of a past period (it goes into the clarifying calculation of
//! that period) and the opening balances are roles that are not lines of the return (`match` over
//! [`engine::vat::role::VatPostingRole`]): the rule does not guess them by the account on the other
//! side of the entry. A manual operation names the role in its row (the field «Роль ПДВ»). A row
//! that leaves it blank, although by the shape of its entry it belongs to a line of the return,
//! counts in neither sum: the rule reports its amount apart. The leaf lines are compared before
//! they are rounded to whole hryvnias (Порядок № 21 розд. III п. 4), so the equality is exact. The
//! return is the sum payable of ПКУ п. 200.1, and the balance of 641 shows the same debt in the
//! books (Закон № 996-XIV ст. 11 ч. 1: the reporting is made on the data of the books). Порядок
//! № 21: **(unverified)** the redaction.
//!
//! The rule is declared with the template Т9 `FormLine` (`engine::invariants::FormLine`): the
//! return and the turnovers of 641 are two forms of the owner, each computed once per month and
//! check. It is checked at the filing (gate `APPROVE`): the fill of J0200126 / F0200126 runs the
//! filing gate of the template for the period of the return (one check, one rule), and
//! `integrity.start` reports it for every month with VAT data.
//!
//! Its outcome is `WARN`: a mismatch does not forbid the filing, because the return is right by the
//! tax documents and the books may be the ones to fix. But the package is exported only on the
//! accountant's confirmation (`regforms.export` with `confirmed: true`, [`filing_problems`] gives
//! it as [`Filing::confirm`]), and the section «ПДВ» shows it in «Потребує уваги»
//! (`crate::review::signals`, `vat.declaration_mismatch`). The file itself is rejected only by its
//! XSD, its arithmetic and its missing details. With the roles of the entries the rule may become
//! an error again.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::invariants::{FormLine, FormSource, LineBreach, LineCheck, Span, Term};
use engine::prelude::*;
use engine::{Area, Basis, CheckCtx, Cost, Finding, Gate, Level, Outcome};
use engine::{RuleMeta, report::std_params};

use crate::model::rates::money;
use crate::vat_return::domain::lines::{
    CREDIT, LIABILITIES, SECTION_I_LINE_CODES, SECTION_II_LINE_CODES,
};
use crate::vat_return::queries::declaration::first_period;
use engine::accounting::vat::role::{DeclarationPart, RoleReader, RoleSource, VatPostingRole};

/// Code of the rule.
pub const DECLARATION_MATCHES_LEDGER: &str = "vat.declaration_matches_ledger";

const PKU: &str = "Податковий кодекс України";

/// Returns the turnovers of 641 (ПДВ) for a period by the roles of the entries
/// (`engine::vat::role`), as `(liabilities, credit)`: the entries declared in the period whose role
/// is a line of the return (the liabilities and their adjustments, the credit and its adjustments),
/// signed by the side of 641 «ПДВ» ([`engine::vat::role::effect`]). The payment, the refund, a
/// fine, an offset between taxes, a technical transfer, a correction of a past period and an
/// opening balance are not lines of the return: `match` names every role.
///
/// It reads the entries of the period and the later ones: an entry belongs to the period of the
/// return that declares it (a tax invoice of type 14 registered in time after its month belongs to
/// its month, and so does a decreasing adjustment registered in time after its month), not only to
/// the period of its date.
///
/// A row of a manual operation that names no role (empty «Роль ПДВ») but whose shape would make it
/// a line of the return is not guessed from its correspondence (for 641 / 643 / 644). It counts in
/// neither part, and its amount, the third figure, is reported separately («роль ПДВ не вказана»).
fn ledger(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: &engine::tax_profile::VatReturnPeriod,
) -> Result<(Amount, Amount, Amount)> {
    let entries = ctx.gl_entries(&EntryQuery {
        org: Some(*org),
        from: Some(period.from()),
        account: Some(engine::acc::TAXES.code().into()),
        ..Default::default()
    })?;
    let mut roles = RoleReader::new(ctx)?;
    let (mut liabilities, mut credit, mut unnamed) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
    for e in entries {
        let Some(posting) = roles.role(&e)? else {
            continue;
        };
        if posting.declared < period.from() || posting.declared > period.to() {
            continue;
        }
        if posting.source == RoleSource::Unnamed && posting.role.part().is_some() {
            unnamed += e.entry.amount;
            continue;
        }
        match posting.role {
            VatPostingRole::Liability | VatPostingRole::LiabilityAdjustment => {
                liabilities += roles.effect(&e.entry, DeclarationPart::Liabilities);
            }
            VatPostingRole::Credit | VatPostingRole::CreditAdjustment => {
                credit += roles.effect(&e.entry, DeclarationPart::Credit);
            }
            VatPostingRole::PastCorrection
            | VatPostingRole::Penalty
            | VatPostingRole::Payment
            | VatPostingRole::Refund
            | VatPostingRole::Offset
            | VatPostingRole::Transfer
            | VatPostingRole::Opening
            | VatPostingRole::Pending => {}
        }
    }
    Ok((liabilities, credit, unnamed))
}

/// Returns the return period of a span of the rule: the period looked up by the month of the span's
/// end ([`span_of_return`] sets the end to the last day of the month or the quarter of the period).
fn period_of_span(
    ctx: &ReadCtx<'_>,
    org: &Id,
    span: &Span,
) -> Result<engine::tax_profile::VatReturnPeriod> {
    crate::vat_return::queries::declaration::span_of(ctx, org, Period::of(span.to))
}

/// The span of the rule for a return period (a month, or a quarter for a ФОП, п. 202.3 ПКУ, by the
/// period of the return): from its first day to the day its deadlines count from (the end of its
/// month or quarter), named by the period.
pub fn span_of_return(period: &engine::tax_profile::VatReturnPeriod) -> Span {
    // A month is labelled as the texts of the rule word it («жовтень 2026»); a quarter gets its
    // name.
    let label = match period.kind() {
        engine::tax_profile::VatPeriodKind::Month => period.key_month().label_ua(),
        engine::tax_profile::VatPeriodKind::Quarter => period.label(),
    };
    Span {
        from: period.from(),
        to: period.deadline_base(),
        label,
    }
}

/// The span of the return period of `org` that contains `date` (for a month inside a quarter of a
/// ФОП, the quarter so far).
pub fn span_holding(ctx: &ReadCtx<'_>, org: &Id, date: NaiveDate) -> Result<Span> {
    Ok(span_of_return(
        &engine::tax_profile::vat_return_period_holding(ctx, org, date)?,
    ))
}

/// The unrounded lines of the return that the rule compares (the form of the template): the figures
/// of the return period, as exact sums of its months.
fn declaration_lines(ctx: &ReadCtx<'_>, org: &Id, span: &Span) -> Result<BTreeMap<String, Amount>> {
    let f = crate::vat_return::queries::declaration::span_figures(
        ctx,
        org,
        &period_of_span(ctx, org, span)?,
    )?;
    Ok(LIABILITIES
        .iter()
        .chain(CREDIT)
        .map(|l| (l.to_string(), f.exact(l).1))
        .collect())
}

/// The turnovers of 641 (ПДВ) of the return period, both computed by one pass over the entries.
fn ledger_lines(ctx: &ReadCtx<'_>, org: &Id, span: &Span) -> Result<BTreeMap<String, Amount>> {
    let (liabilities, credit, unnamed) = ledger(ctx, org, &period_of_span(ctx, org, span)?)?;
    Ok(BTreeMap::from([
        ("liabilities".to_string(), liabilities),
        ("credit".to_string(), credit),
        (UNNAMED.to_string(), unnamed),
    ]))
}

/// The VAT return of a month (J0200126 / F0200126) before rounding.
const DECLARATION: FormSource = FormSource {
    code: "vat_return",
    compute: declaration_lines,
};

/// The turnovers of 641 (ПДВ) by the roles of the entries.
const LEDGER: FormSource = FormSource {
    code: "vat_ledger_641",
    compute: ledger_lines,
};

/// The line of [`LEDGER`] that holds the amount of the manual operation rows without a role.
const UNNAMED: &str = "unnamed";

/// The part of the third comparison: the rows of manual operations without a role.
const UNNAMED_PART: &str = "роль ПДВ не вказана";

/// The comparisons of the rule: the liabilities, the credit, and no row of a manual operation on
/// 641 (ПДВ) without a role.
const CHECKS: &[LineCheck] = &[
    LineCheck::equal(
        "податкові зобов'язання",
        &[(
            1,
            Term::Lines {
                form: DECLARATION,
                lines: SECTION_I_LINE_CODES,
            },
        )],
        &[(
            1,
            Term::Lines {
                form: LEDGER,
                lines: &["liabilities"],
            },
        )],
    )
    .named(
        "рядки 1–7, з яких складається рядок 9",
        "проводки 641 (ПДВ) з роллю «податкові зобов'язання» за період декларації",
    ),
    LineCheck::equal(
        "податковий кредит",
        &[(
            1,
            Term::Lines {
                form: DECLARATION,
                lines: SECTION_II_LINE_CODES,
            },
        )],
        &[(
            1,
            Term::Lines {
                form: LEDGER,
                lines: &["credit"],
            },
        )],
    )
    .named(
        "рядки 10–15, з яких складається рядок 17 без рядка 16",
        "проводки 641 (ПДВ) з роллю «податковий кредит» за період декларації",
    ),
    LineCheck::equal(
        UNNAMED_PART,
        &[],
        &[(
            1,
            Term::Lines {
                form: LEDGER,
                lines: &[UNNAMED],
            },
        )],
    )
    .named(
        "проводки без ролі не входять у рядки",
        "рядки ручних операцій на 641 (ПДВ) без ролі ПДВ",
    ),
];

fn message(b: &LineBreach<'_>) -> String {
    if b.check.part == UNNAMED_PART {
        return format!(
            "Декларація з ПДВ за {}: роль ПДВ не вказана в рядках ручних операцій на 641 (ПДВ) на суму {} — програма не тлумачить ручну проводку з кореспонденції, тож у звірку з рядками декларації вона не входить. Вкажіть у рядку ручної операції «Роль ПДВ»",
            b.span.label,
            money(b.right),
        );
    }
    format!(
        "Декларація з ПДВ за {}: {} ({}, до округлення) — {}, а в обліку ({}) — {} (різниця {})",
        b.span.label,
        b.check.part,
        b.check.left_name,
        money(b.left),
        b.check.right_name,
        money(b.right),
        money(b.difference),
    )
}

fn link(org: &Id, b: &LineBreach<'_>) -> Link {
    Link::Report {
        code: "vat.declaration_lines".into(),
        params: std_params(org, b.span.from, b.span.to, json!({})),
    }
}

/// Replaces the template's default key and figures with the rule's own.
fn finish(f: Finding, b: &LineBreach<'_>) -> Finding {
    f.key(json!({"part": b.check.part, "month": b.span.to}))
        .details(json!({
            "part": b.check.part,
            "declaration": b.left,
            "ledger": b.right,
            "difference": b.difference,
            "period": b.span.from,
        }))
}

/// The last day of the month of `date`.
fn month_end(date: NaiveDate) -> NaiveDate {
    kernel::dates::last_day_of_month(date)
}

/// The return periods in the area of a check, each a month or a quarter of a ФОП (from the core
/// reader): from the first period with VAT data to the month of the last entry on 641 (or the end
/// of the area). A month inside a quarter falls into the span of its quarter.
fn spans(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<Span>> {
    let Some(first) = first_period(&ctx.read, org)? else {
        return Ok(Vec::new());
    };
    let entries = ctx.read.gl_entries(&EntryQuery {
        org: Some(*org),
        to: area.to,
        account: Some(engine::acc::TAXES.code().into()),
        ..Default::default()
    })?;
    let last = entries
        .iter()
        .map(|e| e.moment.date)
        .max()
        .into_iter()
        .chain(area.to)
        .max()
        // saturate: no months in the area: the first month
        .unwrap_or(first.last_day())
        .max(first.last_day());
    // The period holding the last entry is checked in full: a quarter of a ФОП is looked up by its
    // last month, which comes after the month of the entry.
    let until = engine::tax_profile::vat_return_period_holding(&ctx.read, org, last)?
        .deadline_base()
        .max(month_end(last));
    let mut out: Vec<Span> = Vec::new();
    let mut month = first;
    while month.first_day() <= until {
        match engine::tax_profile::vat_return_of_month(&ctx.read, org, month)? {
            engine::tax_profile::ReturnOfMonth::Return(period) => {
                let end = period.deadline_base();
                let in_area =
                    area.from.is_none_or(|f| end >= f) && area.to.is_none_or(|t| end <= t);
                if in_area && out.last().is_none_or(|s| s.to != end) {
                    out.push(span_of_return(&period));
                }
            }
            // A month inside the quarter of a ФОП: checked with its quarter.
            engine::tax_profile::ReturnOfMonth::InsideOf(_) => {}
        }
        month = month.next();
    }
    Ok(out)
}

fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(PKU, "п. 200.1", 2026, 11, 1))
        .also(Basis::verified(
            "Закон № 996-XIV",
            "ст. 11 ч. 1",
            2026,
            4,
            1,
        ))
        .also(Basis::new(
            "Порядок заповнення і подання декларації з ПДВ (наказ Мінфіну від 28.01.2016 № 21)",
            "розд. V",
        ))
        .area("vat")
        .level(Level::L4)
        // The filing of the return (the fill of J0200126 / F0200126): a warning the accountant
        // confirms before the export.
        .gate(Gate::Approve)
        .outcome(Outcome::Warn)
        .legal_paths(&[
            crate::invoices::documents::TAX_INVOICE,
            crate::invoices::documents::TAX_ADJUSTMENT,
            crate::invoices::documents::INCOMING,
            crate::invoices::documents::INCOMING_ADJUSTMENT,
        ])
        .since("0.5.0")
        .cost(Cost::PerOrgPeriod)
        .registers(&[crate::registers::vat_invoices::REGISTER])
        .accounts(&[engine::acc::TAXES.code()])
}

/// `vat.declaration_matches_ledger`, declared with the template Т9 `FormLine` (see the module
/// documentation).
pub const DECLARATION_MATCHES_LEDGER_RULE: FormLine = FormLine::new(
    DECLARATION_MATCHES_LEDGER,
    "Декларація з ПДВ відповідає оборотам рахунку 641 (ПДВ)",
    "ПКУ п. 200.1 (сума до сплати — різниця зобов'язань і кредиту періоду); Закон № 996-XIV ст. 11 ч. 1 (звітність — на підставі даних обліку); Порядок заповнення декларації з ПДВ (наказ Мінфіну № 21) (редакцію ще звіряємо)",
    spans,
)
.checks(CHECKS)
.message(message)
.cause("Рядки декларації складаються з податкових документів (регістр ПН і РК, митні декларації), а сума до сплати в обліку — із сальдо 641: частину податкових документів не відображено в обліку, або проводку з ПДВ зроблено без податкового документа")
.fix("Звірте розшифровку декларації з карткою рахунку 641 (ПДВ) за місяць: проводку з ПДВ без податкового документа замініть податковим документом, а документ, з якого рядок декларації взято хибно, виправте. Якщо декларація правильна, її можна вивантажити з підтвердженням")
.link(link)
.finish(finish)
.meta(meta);

/// The rule's verdict on a return being filed (the filing gate of the template,
/// [`FormLine::filing`]), according to the outcome the registry gives the rule.
#[derive(Debug, Default)]
pub struct Filing {
    /// The findings that refuse the export (`BUSINESS` / `BUG`) or are remarks of the package
    /// (`INFO`), with the code of the rule (`regforms::Filled::filing`).
    pub findings: engine::invariants::Filing,
    /// `WARN`: the package is exported only on the accountant's confirmation
    /// (`VatNotice::DeclarationLedgerMismatch`).
    pub confirm: Vec<String>,
}

/// Returns the findings of the rule for the period of a return being filed, as filling the form
/// reports them ([`Filing`]).
pub fn filing_problems(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<Filing> {
    let span = span_of_return(&crate::vat_return::queries::declaration::span_of(
        ctx, org, period,
    )?);
    let mut filing = DECLARATION_MATCHES_LEDGER_RULE.filing(ctx, org, &span)?;
    let registry = ctx.app().rule_registry();
    let outcome = registry
        .position(DECLARATION_MATCHES_LEDGER)
        .map(|i| registry.meta(i).outcome);
    Ok(if outcome == Some(Outcome::Warn) {
        let confirm = filing.take_warnings();
        Filing {
            findings: filing,
            confirm,
        }
    } else {
        Filing {
            findings: filing,
            confirm: Vec::new(),
        }
    })
}

/// Registers the rule.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.rule(DECLARATION_MATCHES_LEDGER_RULE);
}
