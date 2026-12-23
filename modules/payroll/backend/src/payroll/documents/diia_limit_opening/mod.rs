//! Document `payroll.diia_limit_opening` «Дохід спеціалістів Дія Сіті до початку обліку» (ВДЛ-):
//! the income taxed at 5 % that this resident accrued to each specialist (an employee or a gig
//! specialist) from 1 January to the start of accounting in the program, for the annual limit of
//! 240 000 € (ПКУ пп. 170.14¹.3). A row with 0 is an answer («no such income»); for a specialist
//! without a row, the report says that his income before the start is not counted.
//!
//! The limit is for the calendar year: «до загального (річного) оподатковуваного доходу … розмір
//! якого не перевищує еквівалент 240 тисяч євро за календарний рік», and the income taxed at 18 %
//! by пп. 170.14¹.4–170.14¹.6 is not in it. A resident that starts accounting in the program after
//! 1 January enters here the income of the months before the start taxed at 5 %, taken from the
//! previous program. «Початкові дані для середнього заробітку» are a different base (the averages
//! of Порядки № 100 і № 1266) and carry no rate, so the limit does not use them.
//!
//! The document is dated the first day of accounting, one per year. Posting writes nothing: the
//! limit control ([`crate::payroll::queries::diia::limit`]) reads the posted document of the year.

pub mod print {
    pub mod limit_opening_note;
}

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use engine::app::{ItemRef, Menu};
use engine::kinds::Employee;
use engine::notice::Notice;
use engine::prelude::*;

use crate::payroll::rules::notices::PayrollDocNotice as N;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, Kind, NoFields, Ref, TableId,
    TypedRow,
};
use engine::{Placement, Visibility};

use engine::people::EMPLOYED_ON;

engine::document_kind!(
    /// «Дохід спеціалістів Дія Сіті до початку обліку».
    pub DiiaLimitOpening = "payroll.diia_limit_opening"
);
engine::typed_document!(
    DiiaLimitOpening => header = NoFields, tables = DiiaLimitOpeningTables, totals = DiiaLimitOpeningTotals
);

/// The document type.
pub struct DiiaLimitOpeningType;

/// The preferential income of a specialist before the start of accounting.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DiiaLimitOpeningLine {
    #[field(party(role = EMPLOYEE),
        label = "Працівник",
        choice(
            EMPLOYED_ON.by_context(ChoiceContextKey::Date)
                .soft()
                .message("Працівник «{value}» не працює в організації у перший день обліку; гіг-спеціаліста вносять і без трудового договору")
        )
    )]
    pub employee: Ref<Employee>,
    #[field(
        label = "Сума, грн",
        hint = "Дохід за ставкою ПДФО 5 %. Працівник — і штатний, і гіг-спеціаліст. Зарплата чи винагорода за гіг-контрактом, нарахована спеціалістові цією організацією з 1 січня до дати початку обліку й оподаткована ПДФО за ставкою 5 % (пп. 170.14¹.2 ПКУ), — за даними попередньої програми: додаток 4ДФ за ці місяці, ознаки доходу 101 і 102, з яких податок утримано за 5 %. Дохід, оподаткований за 18 % за пп. 170.14¹.4–170.14¹.6 (місяці невідповідності вимогам), не вносьте: до ліміту він не входить. 0 — такого доходу не було. «Початкові дані для середнього заробітку» сюди не переносьте: у них інша база"
    )]
    pub amount: Amount,
}

/// The table part.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct DiiaLimitOpeningTables {
    #[table(label = "Працівники")]
    pub rows: Vec<DiiaLimitOpeningLine>,
}

/// The totals: the sum of the rows.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct DiiaLimitOpeningTotals {
    #[field(no_meta, default)]
    pub total: Amount,
}

pub(crate) const ROWS: TableId<DiiaLimitOpeningLine, DiiaLimitOpeningTables> =
    DiiaLimitOpeningTables::F.rows;

impl DocumentType for DiiaLimitOpeningType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            DiiaLimitOpening::CODE,
            "Дохід спеціалістів Дія Сіті до початку обліку (ліміт 240 000 €)",
            "Дохід Дія Сіті до початку обліку",
        )
        .total_labels(&[engine::meta::total_labels::TOTAL])
        .number_prefix("ВДЛ-")
        .printable()
        .tables_of::<DiiaLimitOpeningTables>()
    }

    fn fill(&self, _ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = DiiaLimitOpeningLine::F;
        let mut total = Amount::ZERO;
        for r in doc.rows(ROWS.name()) {
            if let Some(a) = r.read(f.amount)? {
                total += a;
            }
        }
        doc.totals.write(DiiaLimitOpeningTotals::F.total, total);
        Ok(())
    }

    /// A new document is dated by the first day of accounting (the only date it is meant for),
    /// not by today.
    fn new_draft(
        &self,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _based_on: Option<&Document>,
    ) -> Result<()> {
        if let Some(first) = engine::closing::accounting_start(ctx, &doc.org)? {
            doc.date = first;
        }
        Ok(())
    }

    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: engine::document::Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != engine::document::Phase::Edit {
            return Ok(());
        }
        if let Some(first) = engine::closing::accounting_start(ctx, &doc.org)?
            && first != doc.date
        {
            out.notice(Notice::on(N::DiiaLimitOpeningNotStartDate, FieldError::new(
                "date",
                format!(
                    "Дата вступних даних — перший день обліку в програмі ({}): дохід до цієї дати не повинен бути також у документах програми",
                    kernel::format_date_ua(first)
                ),
            )));
        }
        Ok(())
    }

    /// The closing state of the month is not among the bounded reads of the form: a warning of
    /// the posting.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: engine::document::Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != engine::document::Phase::Commit || !out.shows_warnings() {
            return Ok(());
        }
        // The document makes no movements, but the core's period lock judges every document by its
        // date, with no exception for documents without movements. If the month is already closed,
        // the warning says how to enter the document (the documentation, «Обмеження»).
        let month = Period::of(doc.date);
        if engine::closing::recorded_closed_months(ctx, &doc.org)?.contains(&month) {
            out.notice(Notice::on(N::DiiaLimitOpeningClosedMonth, FieldError::new(
                "date",
                format!(
                    "{} уже закрито. Якщо дата заборони змін — не раніше {}, документ не запишеться, хоча рухів він не робить: тимчасово зніміть дату заборони змін («Налаштування» → «Дата заборони змін»), запишіть і проведіть документ, потім поверніть дату",
                    capitalize(&month.label_ua()),
                    kernel::format_date_ua(doc.date)
                ),
            )));
        }
        Ok(())
    }
}

/// The label of a month with a capital letter («Листопад 2026»).
fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Invariants: at least one row, employees of the organization, non-negative amounts, a date after
/// 1 January (with a start on 1 January there is no income before it), one document a year.
impl DocInvariants for DiiaLimitOpening {
    type Reading = DocDraft<DiiaLimitOpening>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let f = DiiaLimitOpeningLine::F;
        doc.strict_fields(&[], &[ROWS.column(f.amount), ROWS.column(f.employee)])?;
        let date = doc.doc.date;
        if date.month() == 1 && date.day() == 1 {
            errors.push(FieldError::new(
                "date",
                "Облік починається з 1 січня: доходу до початку обліку цього року немає, вступні дані не потрібні",
            ));
        }
        let rows = &doc.tables.rows;
        if rows.is_empty() {
            errors.push(FieldError::new(ROWS.name(), "Додайте хоча б один рядок"));
        }
        for (i, row) in rows.iter().enumerate() {
            if row.amount.is_some_and(|a| a.is_negative()) {
                errors.push(ROWS.row_error(i, f.amount, "Сума доходу не може бути від'ємною"));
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
        if let Some(other) = of_year(ctx, &doc.doc.org, date.year())?
            && other.doc != doc.doc.id
        {
            errors.push(FieldError::new(
                "date",
                format!(
                    "Дохід спеціалістів Дія Сіті до початку обліку за {} рік уже введено документом {}: змініть його",
                    date.year(),
                    other.number
                ),
            ));
        }
        Ok(())
    }
}

/// The posted opening income of a year.
#[derive(Debug, Clone, PartialEq)]
pub struct LimitOpening {
    pub doc: Id,
    pub number: String,
    /// The first day of accounting the income runs up to (the document date).
    pub date: NaiveDate,
    /// Preferential income by employee (a row with 0 means it was entered and there is no income at
    /// 5 %).
    pub income: BTreeMap<Id, Amount>,
}

/// The posted «Дохід спеціалістів Дія Сіті до початку обліку» of an organization for a
/// year (the latest posted document wins; one a year by the invariants).
pub fn of_year(ctx: &dyn PostingReads, org: &Id, year: i32) -> Result<Option<LimitOpening>> {
    let Some(first) = NaiveDate::from_ymd_opt(year, 1, 1) else {
        return Ok(None);
    };
    let mut found = None;
    for doc in ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![DiiaLimitOpening::CODE.into()]),
        status: Some(DocStatus::Posted),
        from: Some(first),
        ascending: true,
        ..Default::default()
    })? {
        if doc.date.year() != year {
            break;
        }
        let mut income: BTreeMap<Id, Amount> = BTreeMap::new();
        for row in doc.table(ROWS)? {
            *income.entry(row.employee.id()).or_insert(Amount::ZERO) += row.amount;
        }
        found = Some(LimitOpening {
            doc: doc.id,
            number: doc.number.clone(),
            date: doc.date,
            income,
        });
    }
    Ok(found)
}

/// Registers the document type as an opening of the books, like «Початкові дані для середнього
/// заробітку»: restricted, granted by the brick `manual_entries`.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(DiiaLimitOpeningType)
        .print(print::limit_opening_note::LimitOpeningNote)
        .typed::<DiiaLimitOpening>()
        .restricted()
        .invariants();
    m.contribute::<engine::access::Grants>(OPENING_TO_MANUAL_ENTRIES);
    // «Зарплата» → «Документи», a resident only
    m.menu(Menu::place(
        ItemRef::of::<DiiaLimitOpening>(),
        Placement::new("payroll", "documents", 45)
            .visible(Visibility::flag(engine::ProfileFlag::DiiaCityResident)),
    ));
}

/// The opening income in the brick of the core «Ручні операції й введення залишків».
const OPENING_TO_MANUAL_ENTRIES: engine::access::Grant = engine::access::Grant::into_brick(
    engine::access::bricks::MANUAL_ENTRIES,
    &[engine::access::Part::doc::<DiiaLimitOpening>(
        engine::access::Level::Work,
    )],
);
