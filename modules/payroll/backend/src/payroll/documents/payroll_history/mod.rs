//! Document `payroll.history` «Початкові дані для середнього заробітку»: the earnings of the months
//! before the program was used. They are data «до початку обліку» by their own months, not an
//! accrual of a month of the program, so the document moves no register: the turnovers of
//! `payroll.accruals` for a month are the accruals of that month (= Кт 661, Закон № 996-XIV ст. 9
//! ч. 3). The averages read the rows through [`initial_facts`], and the frame of a year through the
//! port [`PreStartSource`].
//!
//! The document is a structure: a row of «Нарахування минулих місяців» is [`HistoryLine`], the
//! table part is [`PayrollHistoryTables`] and the totals are [`PayrollHistoryTotals`]. The form
//! metadata is generated from them.

use chrono::NaiveDate;
use engine::kinds::Employee;
use engine::prelude::*;
use engine::typed::{
    AnyDocRef, DocDraft, DocFields, DocInvariants, DocTables, DocTotals, Kind, NoFields, Ref,
    TableId, TypedRow,
};
use kernel::Days;

use engine::year_frame::{PreStartData, PreStartEntry, PreStartPart, PreStartSource, YearFrame};

use crate::payroll::model::catalogs::accrual_kind::AccrualKindItem;
use crate::payroll::registers::payroll_accruals::AccrualFact;

engine::document_kind!(
    /// «Початкові дані для середнього заробітку».
    pub PayrollHistory = "payroll.history"
);
engine::typed_document!(
    PayrollHistory => header = NoFields, tables = PayrollHistoryTables, totals = PayrollHistoryTotals
);

/// «Початкові дані для середнього заробітку»: earnings of months before the system was used.
pub struct PayrollHistoryType;

pub const HISTORY_DOC: &str = PayrollHistory::CODE;

/// A row of «Нарахування минулих місяців»: the earnings of a month of an employee.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct HistoryLine {
    #[field(party(role = EMPLOYEE),
        label = "Працівник",
        choice(
            ChoiceParam::field("@employedIn", Self::F.period.name())
                .soft()
                .message("Працівник «{value}» не працював в організації в цьому місяці")
        )
    )]
    pub employee: Ref<Employee>,
    #[field(label = "Місяць")]
    pub period: Period,
    #[field(label = "Вид нарахування")]
    pub kind: Ref<AccrualKindItem>,
    #[field(label = "Сума", default)]
    pub amount: Amount,
    /// Calendar days of the month (the check of the document).
    #[field(
        label = "Дні тимчасової непрацездатності",
        default,
        hint = "Виключаються із середнього для лікарняних (Порядок № 1266); для відпусток не виключаються — лікарняні входять у заробіток (Порядок № 100, п. 3)"
    )]
    pub excluded_days: Days,
    #[field(
        label = "Дні без збереження заробітної плати",
        default,
        hint = "Відпустки без збереження, догляд за дитиною, декрет: виключаються з усіх середніх"
    )]
    pub unpaid_days: Days,
    #[field(
        label = "Премія за період з",
        hint = "Період, за який нараховано премію (п. 3 Порядку № 100: у середній — частками з місяця нарахування)"
    )]
    pub bonus_from: Option<NaiveDate>,
    #[field(label = "Премія за період по")]
    pub bonus_to: Option<NaiveDate>,
}

/// The table parts of the document.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct PayrollHistoryTables {
    #[table(label = "Нарахування минулих місяців")]
    pub rows: Vec<HistoryLine>,
}

/// The totals: the sum of the rows.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct PayrollHistoryTotals {
    #[field(no_meta, default)]
    pub total: Amount,
}

const ROWS: TableId<HistoryLine, PayrollHistoryTables> = PayrollHistoryTables::F.rows;

impl DocumentType for PayrollHistoryType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            HISTORY_DOC,
            "Початкові дані для середнього заробітку",
            "Початкові дані для середнього заробітку",
        )
        .total_labels(&[engine::meta::total_labels::TOTAL])
        .number_prefix("ПД-")
        .tables_of::<PayrollHistoryTables>()
    }

    fn fill(&self, _ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = HistoryLine::F;
        let mut total = Amount::ZERO;
        for r in doc.rows(ROWS.name()) {
            // A blank amount of a row counts as zero.
            total += r.read_or_default(f.amount)?;
        }
        // Written also when zero, as the totals always were.
        doc.totals.write(PayrollHistoryTotals::F.total, total);
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        // Data «до початку обліку», no movement of a month: read by [`initial_facts`].
        Ok(MovementSet::new())
    }
}

/// The posted initial data of an organization (of `employee`, if given) that is visible at `bound`
/// (the documents before it, without `exclude`), as facts of the accrual history
/// ([`InitialData::facts`]).
pub fn initial_facts(
    ctx: &dyn PostingReads,
    org: &Id,
    employee: Option<&Ref<Employee>>,
    bound: MomentBound,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<AccrualFact>> {
    InitialData::load(ctx, org)?.facts(employee, bound, exclude)
}

/// The posted «Початкові дані для середнього заробітку» of an organization, read once: a
/// calculation over many employees (the payroll of a month) takes the facts of each of them from
/// the same reading ([`Self::facts`]).
pub struct InitialData {
    docs: Vec<Document>,
}

impl InitialData {
    pub fn load(ctx: &dyn PostingReads, org: &Id) -> Result<Self> {
        Ok(Self {
            docs: posted(ctx, org, None)?,
        })
    }

    /// The posted initial data of one employee of `org`: the documents that name the employee in a
    /// row, found by the index of parties. It is a bounded read, for both a draft hook and a
    /// calculation of one employee ([`Self::facts`] keeps only the employee's rows).
    pub fn load_of(
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        employee: Ref<Employee>,
    ) -> Result<Self> {
        Ok(Self {
            docs: crate::queries::page::posted_of_parties(
                ctx,
                org,
                &[HISTORY_DOC],
                &[employee.id()],
                None,
                None,
            )?,
        })
    }

    /// Facts of the accrual history from the documents visible at `bound` (of `employee`, if
    /// given), without `exclude`. Each is taken by the month of its row, with the days that the row
    /// excludes from the averages and the period of a bonus (both ends or none, as the averages
    /// spread it).
    pub fn facts(
        &self,
        employee: Option<&Ref<Employee>>,
        bound: MomentBound,
        exclude: Option<AnyDocRef>,
    ) -> Result<Vec<AccrualFact>> {
        let mut facts = Vec::new();
        for doc in &self.docs {
            if exclude.is_some_and(|x| doc.id == x.id()) || !bound.includes(doc.moment()) {
                continue;
            }
            for row in doc.table(ROWS)? {
                if employee.is_some_and(|e| *e != row.employee) {
                    continue;
                }
                let (bonus_from, bonus_to) = match (row.bonus_from, row.bonus_to) {
                    (Some(f), Some(t)) => (Some(f), Some(t)),
                    _ => (None, None),
                };
                facts.push(AccrualFact {
                    recorder: doc.id,
                    moment: doc.moment(),
                    employee: row.employee.id(),
                    kind: row.kind.id(),
                    action: row.period,
                    esv_month: None,
                    amount: row.amount,
                    days: 0,
                    excluded_days: row.excluded_days,
                    unpaid_days: row.unpaid_days,
                    initial: true,
                    bonus_from,
                    bonus_to,
                });
            }
        }
        Ok(facts)
    }
}

/// The posted «Початкові дані для середнього заробітку» of an organization, in the order of their
/// moments; with `to`, only those dated up to it.
fn posted(ctx: &dyn PostingReads, org: &Id, to: Option<NaiveDate>) -> Result<Vec<Document>> {
    ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![HISTORY_DOC.into()]),
        status: Some(DocStatus::Posted),
        to,
        ascending: true,
        ..Default::default()
    })
}

/// The initial data in the frame of a year whose books started after 1 January. A document with a
/// row for a month of that year before the start of the books is data «до початку обліку» of the
/// year. The frame tells the forms it is there; the figures stay with the averages.
struct HistoryPreStart;

impl PreStartSource for HistoryPreStart {
    fn pre_start(&self, ctx: &dyn PostingReads, frame: &YearFrame) -> Result<PreStartData> {
        let mut data = PreStartData::default();
        let Some((from, before)) = frame.pre_start_range() else {
            return Ok(data);
        };
        for doc in posted(ctx, frame.org(), None)? {
            let months: Vec<Period> = doc
                .table(ROWS)?
                .iter()
                .map(|r| r.period)
                .filter(|p| p.last_day() >= from && p.first_day() <= before)
                .collect();
            let Some(last) = months.iter().max() else {
                continue;
            };
            data.entries.push(PreStartEntry {
                part: PreStartPart::Module {
                    code: HISTORY_DOC.to_string(),
                },
                label: format!(
                    "Початкові дані для середнього заробітку {} від {}",
                    doc.number,
                    doc.date.format("%d.%m.%Y")
                ),
                document: Some(doc.id),
                to: last.last_day().min(before),
            });
        }
        Ok(data)
    }
}

/// Invariants of the initial data (`engine::typed::DocInvariants`): at least one row; a month
/// before the month of the document, with the days within it; an amount or days; days not negative;
/// an employee of the organization. The rows are read as a draft: a malformed month is reported
/// with its own text, and a malformed amount, days or employee is reported as the error of its
/// field and stops the document's own checks.
impl DocInvariants for PayrollHistory {
    type Reading = DocDraft<PayrollHistory>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let f = HistoryLine::F;
        doc.strict_fields(
            &[],
            &[
                ROWS.column(f.excluded_days),
                ROWS.column(f.unpaid_days),
                ROWS.column(f.amount),
                ROWS.column(f.employee),
            ],
        )?;
        let doc_month = Period::of(doc.doc.date);
        let rows = &doc.tables.rows;
        if rows.is_empty() {
            errors.push(FieldError::new(ROWS.name(), "Додайте хоча б один рядок"));
        }
        for (i, row) in rows.iter().enumerate() {
            // Blank days count as none.
            let [excluded, unpaid] =
                [row.excluded_days, row.unpaid_days].map(Option::unwrap_or_default);
            if doc.malformed_in_row(ROWS, i, f.period) {
                errors.push(ROWS.row_error(i, f.period, "місяць має формат РРРР-ММ"));
            } else {
                match row.period {
                    Some(p) if p >= doc_month => errors.push(ROWS.row_error(
                        i,
                        f.period,
                        format!(
                            "місяць має бути ранішим за місяць документа ({})",
                            doc_month.label_ua()
                        ),
                    )),
                    Some(p) if excluded + unpaid > Days::new(i64::from(p.days())) => {
                        errors.push(ROWS.row_error(
                            i,
                            f.excluded_days,
                            format!(
                                "у місяці {} лише {}",
                                p.label_ua(),
                                kernel::words::counted(
                                    u64::from(p.days()),
                                    ["календарний день", "календарні дні", "календарних днів"]
                                )
                            ),
                        ))
                    }
                    Some(_) | None => {}
                }
            }
            // saturate: an optional value that was not entered means none (0 / empty), as the form
            // shows it
            if row.amount.unwrap_or_default().is_zero() && excluded.is_zero() && unpaid.is_zero() {
                errors.push(ROWS.row_error(i, f.amount, "заповніть суму або дні, що виключаються"));
            }
            if excluded.get() < 0 || unpaid.get() < 0 {
                errors.push(ROWS.row_error(
                    i,
                    f.excluded_days,
                    "кількість днів не може бути від'ємною",
                ));
            }
            if let Some(emp) = row.employee
                && let Some(item) = ctx.catalog_item_opt(&emp.id())?
                && item.org != Some(doc.doc.org)
            {
                errors.push(ROWS.row_error(
                    i,
                    f.employee,
                    format!("працівник «{}» належить іншій організації", item.name),
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(PayrollHistoryType)
        .typed::<PayrollHistory>()
        .restricted()
        .invariants();
    m.contribute::<engine::access::Grants>(HISTORY_TO_MANUAL_ENTRIES);
    m.contribute::<dyn PreStartSource>(HistoryPreStart);
}

/// The earnings before the start of accounting open the books, like the opening balances. So this
/// is a restricted type that the brick `manual_entries` grants: the chief accountant enters them,
/// not the payroll accountant (by design).
const HISTORY_TO_MANUAL_ENTRIES: engine::access::Grant = engine::access::Grant::into_brick(
    engine::access::bricks::MANUAL_ENTRIES,
    &[engine::access::Part::doc::<PayrollHistory>(
        engine::access::Level::Work,
    )],
);
