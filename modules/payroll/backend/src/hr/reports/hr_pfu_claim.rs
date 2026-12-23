//! Report `hr.pfu_claim` «Дані для заяви-розрахунку до ПФУ»: the rows of sections I, II and IV of
//! the заява-розрахунок (Порядок фінансування страхувальників, постанова правління ПФУ від
//! 19.08.2025 № 28-1, додаток 1) for the sick leaves and maternity leaves whose decision on the
//! benefit falls in the period, with the summary rows 1, 2, 4 (days and sums at the expense of the
//! Fund) and the deadline of the claim: 5 working days after the decision (п. 4). The data are
//! typed into the portal of the Fund by hand: there is no exchange. The rows come from
//! [`crate::hr::queries::pfu_claims`].

use chrono::NaiveDate;
use engine::prelude::*;
use engine::report::CellStyle;
use engine::typed::{FieldSet, ReportParams, ReportRowValues};
use kernel::Days;

use crate::domain::text::fmt_date;
use crate::hr::queries::pfu_claims::{self, ClaimRow, Section};
use crate::hr::reports::common::{OrgParams, check_range, read_params};
use crate::hr::rules::notices::HrReportNotice;
use engine::notice::Notice;

/// `hr.pfu_claim` «Дані для заяви-розрахунку до ПФУ».
pub struct PfuClaim;

const TITLE: &str = "Дані для заяви-розрахунку до ПФУ";

/// The parameters of «Дані для заяви-розрахунку до ПФУ»: the period of the decisions.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct PfuClaimParams {
    #[field(flatten)]
    pub org: OrgParams,
    #[field(label = "Рішення з")]
    pub from: NaiveDate,
    #[field(label = "Рішення по")]
    pub to: NaiveDate,
}

/// A row of the report: the summary row of a section of the заява-розрахунок (level 0) or a
/// certificate in that section (level 1). A zero amount shows as blank, as in the other money
/// columns.
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq, Default)]
pub struct PfuClaimRow {
    /// The summary row of the section (1, 2, 4).
    #[column(label = "Рядок")]
    pub line: Option<String>,
    #[column(label = "№ з/п")]
    pub n: Option<i64>,
    /// The person, or the title of the section in a summary row.
    #[column(label = "Прізвище")]
    pub last_name: Option<String>,
    #[column(label = "Власне ім'я")]
    pub first_name: Option<String>,
    #[column(label = "По батькові")]
    pub middle_name: Option<String>,
    #[column(label = "РНОКПП")]
    pub rnokpp: Option<String>,
    #[column(label = "Місце роботи (1–4)")]
    pub employment: Option<String>,
    #[column(label = "Номер листка")]
    pub certificate: Option<String>,
    #[column(label = "Первинний (1) / продовження (2)")]
    pub continuation: Option<String>,
    #[column(label = "Причина (код ЕЛН)")]
    pub cause: Option<String>,
    #[column(label = "З")]
    pub from: Option<NaiveDate>,
    #[column(label = "По")]
    pub to: Option<NaiveDate>,
    #[column(label = "Днів усього")]
    pub days: Option<Days>,
    #[column(label = "Днів коштом ПФУ")]
    pub pfu_days: Option<Days>,
    #[column(label = "Сума всього")]
    pub amount: Option<Amount>,
    #[column(label = "Сума коштом ПФУ")]
    pub pfu_amount: Option<Amount>,
    /// Months of the insurance tenure (графа 21).
    #[column(label = "Страховий стаж, міс.")]
    pub tenure: Option<i64>,
    /// Months of tenure within the last 12 months (графа 22).
    #[column(label = "Стаж за 12 міс.")]
    pub tenure12: Option<i64>,
    #[column(label = "Рішення про призначення")]
    pub decision: Option<NaiveDate>,
    #[column(label = "Строк заяви")]
    pub claim_deadline: Option<NaiveDate>,
    #[column(label = "Заява-розрахунок")]
    pub claim_status: Option<String>,
    #[column(label = "Номер заяви")]
    pub claim_ref: Option<String>,
    #[column(label = "Документ")]
    pub document: Option<String>,
}

/// The report totals: the sums of the certificates (zero included).
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq)]
struct PfuClaimTotals {
    #[column(label = "Сума всього")]
    amount: Amount,
    #[column(label = "Сума коштом ПФУ")]
    pfu_amount: Amount,
}

/// A money cell of a flow column: a zero is left blank (`ReportRow::amount`).
fn flow(a: Amount) -> Option<Amount> {
    (!a.is_zero()).then_some(a)
}

fn row(n: usize, r: &ClaimRow) -> ReportRow {
    let cells = PfuClaimRow {
        // saturate: a report or a read method shows a missing value as empty (0 / blank); it writes
        // nothing to the books
        n: i64::try_from(n).ok(),
        last_name: Some(r.person.last_name.clone()),
        first_name: Some(r.person.first_name.clone()),
        middle_name: Some(r.person.middle_name.clone()),
        rnokpp: Some(r.person.rnokpp.clone()),
        employment: Some(r.employment.to_string()),
        certificate: Some(r.certificate.clone()),
        continuation: Some(r.continuation.to_string()),
        cause: Some(r.cause.to_string()),
        from: Some(r.from),
        to: Some(r.to),
        days: Some(Days::new(r.days)),
        pfu_days: Some(Days::new(r.pfu_days)),
        amount: flow(r.amount),
        pfu_amount: flow(r.pfu_amount),
        // Section II has only the tenure of the last 12 months (графа 18).
        tenure: r.tenure.filter(|_| r.section != Section::Maternity),
        tenure12: r.tenure12,
        decision: r.decision,
        claim_deadline: r.claim.deadline(),
        claim_status: Some(r.claim.text("Вкажіть дату рішення про призначення")),
        claim_ref: Some(r.claim_ref.clone()),
        document: Some(format!("{} від {}", r.doc_number, fmt_date(r.doc_date))),
        line: None,
    };
    let mut row = ReportRow::of(1, &cells).drill(PfuClaimRow::F.document, Drill::document(r.doc));
    // The sum at the expense of the Fund opens the explanation of the document.
    if let Some(subject) = r.explained {
        row = row.explain(PfuClaimRow::F.pfu_amount.name(), r.doc, subject);
    }
    if r.claim.missed() {
        row.cell_formats.insert(
            PfuClaimRow::F.claim_status.name().into(),
            CellStyle::Negative,
        );
    }
    row
}

impl Report for PfuClaim {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("hr.pfu_claim", TITLE)
            .params(PfuClaimParams::field_metas())
            .sortable(false)
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: PfuClaimParams = read_params(params)?;
        let org = p.org.id();
        let (from, to) = check_range(p.from, p.to, PfuClaimParams::F.to.name())?;
        let mut result = ReportResult::new(
            TITLE,
            format!(
                "Рішення про призначення {}–{}. Порядок фінансування страхувальників (постанова правління ПФУ від 19.08.2025 № 28-1), додаток 1: заява-розрахунок — не пізніше {} робочих днів з дати рішення (п. 4). Листки, оплачені лише роботодавцем (перші 5 днів), фінансування не потребують. Без дати рішення — за датою документа",
                fmt_date(from),
                fmt_date(to),
                days_text(
                    crate::hr::model::norms::keys::PFU_CLAIM_WORKING_DAYS
                        .on(ctx, to)?
                        .map(u64::from)
                )
            ),
            PfuClaimRow::columns(),
        );
        let rows: Vec<ClaimRow> = pfu_claims::load(ctx, &org)?
            .into_iter()
            .filter(|r| {
                // saturate: a report or a read method shows a missing value as empty (0 / blank); it writes
                // nothing to the books
                let d = r.decision.unwrap_or(r.doc_date);
                from <= d && d <= to
            })
            .collect();
        let (mut total, mut total_pfu) = (Amount::ZERO, Amount::ZERO);
        let mut overdue = 0;
        let mut warnings = Vec::new();
        let mut n = 0;
        for section in [Section::Sick, Section::Maternity, Section::Accident] {
            let list: Vec<&ClaimRow> = rows.iter().filter(|r| r.section == section).collect();
            if list.is_empty() {
                continue;
            }
            // The summary table: «Кількість днів» and «Сума» of the financing requested.
            let days: Days = list.iter().map(|r| Days::new(r.pfu_days)).sum();
            let sum = list.iter().fold(Amount::ZERO, |a, r| a + r.pfu_amount);
            let head = PfuClaimRow {
                line: Some(section.row().to_string()),
                last_name: Some(section.title().to_string()),
                pfu_days: Some(days),
                pfu_amount: flow(sum),
                ..PfuClaimRow::default()
            };
            let mut group = ReportRow::of(0, &head).style(RowStyle::Group);
            for r in list {
                n += 1;
                total += r.amount;
                total_pfu += r.pfu_amount;
                if matches!(r.claim, pfu_claims::Term::Overdue(_)) {
                    overdue += 1;
                }
                // The Fund may finance a different sum, so the warnings from the explanation of the
                // sum are passed on.
                for w in &r.warnings {
                    let p = &r.person;
                    let name = [&p.last_name, &p.first_name, &p.middle_name]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join(" ");
                    warnings.push(Notice::new(
                        HrReportNotice::PfuClaimSumMayDiffer,
                        format!("{name}, листок {}: {w}", r.certificate),
                    ));
                }
                group = group.child(row(n, r));
            }
            result.rows.push(group);
        }
        result.totals = PfuClaimTotals {
            amount: total,
            pfu_amount: total_pfu,
        }
        .cells();
        if overdue > 0 {
            result.notice(Notice::new(
                HrReportNotice::PfuClaimOverdue,
                format!(
                    "Строк подання заяви-розрахунку минув: листків — {overdue} (п. 4 Порядку № 28-1)"
                ),
            ));
        }
        result.notices(warnings);
        Ok(result)
    }
}

/// The number of days of a term of Порядок № 28-1 for the subtitle of a report; «—» when the
/// Порядок sets no term on the date.
pub(crate) fn days_text(days: Option<u64>) -> String {
    days.map_or_else(|| "—".to_string(), |d| d.to_string())
}
