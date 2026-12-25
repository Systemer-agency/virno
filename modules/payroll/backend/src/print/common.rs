//! Shared data of the payroll print forms: the organization block of the official HR forms,
//! employee details, signatures, accrual categories and a month's accruals gathered from the
//! monthly payroll and the separate accrual documents.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::accounting::people::position::PositionData;
use engine::kinds;
use engine::prelude::*;
use engine::typed::{AnyDocRef, DocFields, FieldSet, Ref, TypedRow};
use kernel::OnDate;
use print::{data, format};
use serde::Serialize;

use crate::hr::model::catalogs::employee::Employee;
use crate::hr::queries::employment::{Terms, Timeline};
use crate::payroll::calc::{ACCRUAL_DOC, AccrualRow, T_TAXES, doc_period};
use crate::payroll::documents::deduction_order::DeductionOrderHeader;
use crate::payroll::documents::interim::INTERIM_TYPES;
use crate::payroll::model::catalogs::accrual_kind::{BonusPeriod, Kinds, Method};

/// Shared Typst blocks of the module (`#import "/payroll.typ": *`).
pub const PAYROLL_TYP: &str = include_str!("../../templates/payroll.typ");

/// A source with the shared blocks of the module.
pub fn source(template: &'static str, data: Value, file_name: impl Into<String>) -> PrintSource {
    PrintSource::new(template, data, file_name).with_file("/payroll.typ", PAYROLL_TYP)
}

/// Gets the document that a document form prints.
pub fn expect_document<'a>(input: PrintInput<'a>, label: &str) -> Result<&'a Document> {
    match input {
        PrintInput::Document(doc) => Ok(doc),
        PrintInput::Report { .. } | PrintInput::CatalogItem(_) => {
            Err(Error::internal(format!("«{label}» друкується з документа")))
        }
    }
}

/// Forms of order № 489 whose templates were reworked and no longer reproduce the standard form:
/// П-1 has no blocks marked «х», П-3 has no material aid line and no signature of the head of the
/// division, and П-4 has one line for the reason and the grounds of the dismissal. Their approval
/// stamp says «after the sample of the standard form», as on the ОЗ forms; all the mandatory
/// details of ст. 9 Закону № 996-XIV are on them.
const ADAPTED_489_FORMS: &[&str] = &["П-1", "П-3", "П-4"];

/// The reference to a standard form approved by the order of Держкомстат of 05.12.2008 № 489 («Про
/// затвердження типових форм первинної облікової документації зі статистики праці»). A reworked
/// form ([`ADAPTED_489_FORMS`]) reads «Форма № … (за зразком типової форми, наказ Держкомстату від
/// 05.12.2008 № 489)» without «ЗАТВЕРДЖЕНО».
pub fn form_ref_489(form: &str) -> Value {
    if ADAPTED_489_FORMS.contains(&form) {
        return json!([
            format!("Форма № {form}"),
            "(за зразком типової форми,",
            "наказ Держкомстату",
            "від 05.12.2008 № 489)",
        ]);
    }
    json!([
        format!("Типова форма № {form}"),
        "ЗАТВЕРДЖЕНО",
        "наказом Держкомстату України",
        "від 05.12.2008 № 489",
    ])
}

/// The organization of an official form: the full name, the short name and the code (ЄДРПОУ,
/// РНОКПП of a ФОП) with its label.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrgBlock {
    pub name: String,
    pub short: String,
    pub code: String,
    pub code_label: engine::print::PartyCode,
    /// The caption of the code in a text: «код за ЄДРПОУ» for a legal entity, «РНОКПП» for a ФОП
    /// ([`Party::code_caption`]).
    pub code_caption: String,
    /// The caption of the name: «найменування підприємства» / «прізвище, ім'я, по батькові ФОП»
    /// ([`Party::name_caption`]).
    pub name_caption: String,
}

impl OrgBlock {
    /// The organization block: the full name, otherwise the short one.
    pub fn of(org: &Party) -> Self {
        let name = if org.full_name.is_empty() {
            &org.name
        } else {
            &org.full_name
        };
        OrgBlock {
            name: name.clone(),
            short: org.name.clone(),
            code: org.code.clone(),
            code_label: org.code_label,
            code_caption: org.code_caption.clone(),
            name_caption: org.name_caption.clone(),
        }
    }

    /// The block as JSON.
    pub fn to_json(&self) -> Value {
        json_of(self)
    }
}

/// The JSON of a block whose `Serialize` cannot fail (plain structs of strings); `null` if it does
/// fail.
fn json_of(value: &impl Serialize) -> Value {
    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
    // checked when posted)
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// The organization of an official form: full name and ЄДРПОУ. The JSON form of
/// [`OrgBlock::of`].
pub fn org_block(org: &Party) -> Value {
    OrgBlock::of(org).to_json()
}

/// The accrual kind `code` as a note on a print form: «вид нарахування «Допомога по вагітності та
/// пологах»». The leave document posts no entries (the payroll accrues the benefit), so the note
/// names the kind, whose card holds the accounts, instead of a correspondence that the document
/// does not record in the books.
pub fn kind_text(kinds: &Kinds, code: &str) -> Result<String> {
    Ok(format!("вид нарахування «{}»", kinds.by_code(code)?.name))
}

/// `«06» липня 2025 р.` — the date as written on HR orders.
pub fn date_quoted(d: NaiveDate) -> String {
    use chrono::Datelike;
    format!(
        "«{:02}» {} {} р.",
        d.day(),
        format::month_genitive(d.month()),
        d.year()
    )
}

/// `12 000,00 грн`.
pub fn hryvnias(a: Amount) -> String {
    format!("{} грн", format::amount(a))
}

/// Name and classifier code (Класифікатор професій ДК 003) of a position.
pub fn position_text(ctx: &ReadCtx<'_>, id: Option<Id>) -> Result<(String, String)> {
    let Some(id) = id else {
        return Ok((String::new(), String::new()));
    };
    match ctx.catalog_item_opt(&id)? {
        Some(item) => {
            let code = item
                .data
                .read(PositionData::F.classifier_code)?
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                .unwrap_or_default();
            Ok((item.name, code))
        }
        None => Ok((String::new(), String::new())),
    }
}

/// Employment terms of an employee on a date: the HR orders, else the last terms before it,
/// else the card.
pub fn terms_on(tl: &Timeline, emp: &Employee, d: NaiveDate) -> Terms {
    tl.terms_on(d)
        .map(OnDate::into_value)
        .or_else(|| tl.last_terms(d).map(OnDate::into_value))
        .cloned()
        .unwrap_or_else(|| Terms::of_card(emp))
}

/// An employee's details on a form: full name, personnel (табельний) number, РНОКПП, position with
/// its classifier code, salary and rate.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonBlock {
    pub name: String,
    pub tab_number: String,
    pub rnokpp: String,
    pub position: String,
    pub position_code: String,
    pub salary: String,
    pub rate: String,
}

impl PersonBlock {
    /// The details of `emp` under the terms `terms`.
    pub fn of(ctx: &ReadCtx<'_>, emp: &Employee, terms: &Terms) -> Result<Self> {
        let (position, position_code) = position_text(ctx, terms.position.or(emp.position))?;
        Ok(PersonBlock {
            name: emp.name.clone(),
            tab_number: emp.code.clone(),
            rnokpp: emp.rnokpp.clone(),
            position,
            position_code,
            salary: format::amount(terms.salary),
            rate: rate_text(terms.rate.value()),
        })
    }

    /// The block as JSON.
    pub fn to_json(&self) -> Value {
        json_of(self)
    }
}

/// An employee's details on a form: [`PersonBlock::of`] as JSON.
pub fn person(ctx: &ReadCtx<'_>, emp: &Employee, terms: &Terms) -> Result<Value> {
    Ok(PersonBlock::of(ctx, emp, terms)?.to_json())
}

/// A work rate as printed: `1`, `0,5`.
pub fn rate_text(rate: Decimal) -> String {
    format::decimal(rate.normalize(), 0, 4)
}

/// The organization's head who signs HR orders: the name, with «Директор» or, for an individual
/// entrepreneur, «Фізична особа — підприємець» (`print::data::head_position`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HeadSigner {
    pub position: String,
    pub name: engine::kernel::SignatoryName,
}

impl HeadSigner {
    /// The head of `org`.
    pub fn of(org: &Party) -> Self {
        HeadSigner {
            position: print::data::head_position(org).to_string(),
            name: org.director_name.clone(),
        }
    }

    /// The signer as JSON.
    pub fn to_json(&self) -> Value {
        json_of(self)
    }
}

/// The head of the organization signing HR orders. The JSON form of [`HeadSigner::of`].
pub fn head_signature(org: &Party) -> Value {
    HeadSigner::of(org).to_json()
}

/// The payroll sheet column that an accrual kind goes to. It is only how the sheet presents the
/// kind (`templates/payroll_sheet.typ`), not the component of the wage fund (the statistics follow
/// the [`WageFund`] of the kind).
///
/// [`WageFund`]: crate::payroll::model::catalogs::accrual_kind::WageFund
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Category {
    /// «Оплата за окладом»: salary for the time worked and its corrections (top-up to the minimum
    /// wage, indexation, recalculation, the offset of the first-half salary).
    Basic,
    /// «Премії»: every kind with a bonus period.
    Bonus,
    /// Vacation pay and the compensation of unused vacation.
    Vacation,
    /// Sick pay (employer and Pension Fund).
    Sick,
    Other,
    /// Taxable additional benefit, not payable (per diem above the norm).
    Benefit,
}

impl Category {
    /// A kind's column follows its method and flags, not its code, so a kind of the user prints
    /// like the standard kind with the same method and flags. Otherwise the standard and an own
    /// indexation would land in different columns, and the quarterly, annual, holiday and own
    /// bonuses in «Інші нарахування».
    pub fn of(method: Method, bonus_period: Option<BonusPeriod>, tax_only: bool) -> Self {
        if tax_only {
            return Category::Benefit;
        }
        if bonus_period.is_some() {
            return Category::Bonus;
        }
        match method {
            Method::Salary
            | Method::AdvanceOffset
            | Method::Retro
            | Method::Topup
            | Method::Indexation => Category::Basic,
            Method::Vacation | Method::Compensation => Category::Vacation,
            Method::SickEmployer | Method::SickPfu => Category::Sick,
            Method::Maternity
            | Method::Gph
            | Method::Overtime
            | Method::Night
            | Method::Evening
            | Method::Weekend
            | Method::Allowance
            | Method::AverageOther
            | Method::Severance
            | Method::Idle
            | Method::Manual
            | Method::Benefit
            | Method::DelayCompensation
            | Method::ForcedAbsence
            | Method::LowerPaidDifference => Category::Other,
        }
    }
}

/// An accrual kind's category ([`Category::of`]); an unknown kind goes to «Інші нарахування».
pub fn category(kinds: &Kinds, kind: &Id) -> Category {
    // saturate: an accrual of a kind missing from the loaded kinds prints in «Інші нарахування»
    // (the column of a printed form, not an amount)
    kinds.get(kind).map_or(Category::Other, |k| {
        Category::of(k.method, k.bonus_period, k.tax_only)
    })
}

/// One accrual of a month as printed.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub kind: Id,
    pub kind_name: String,
    pub category: Category,
    pub action: Period,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub days: i64,
    pub amount: Amount,
    /// The document rows the line comes from: the document and the row number in `accruals`. There
    /// are several when a form merges rows (the salary of several terms). They are the
    /// `field:accruals/<row>/amount` subjects of the explanations.
    pub rows: Vec<(Id, usize)>,
}

/// Accruals and withholdings of one employee gathered from payroll documents.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EmployeeSums {
    pub lines: Vec<Line>,
    pub by_category: BTreeMap<Category, Amount>,
    /// Days paid by the salary (the first-half salary offset taken back).
    pub worked_days: i64,
    pub pdfo: Amount,
    pub military_levy: Amount,
    pub psp: Amount,
    pub esv: Amount,
    /// Net amount of the separate accrual documents (first-half salary, vacation pay, compensation
    /// of unused vacation), which are paid by their own deadlines.
    pub separate_to_pay: Amount,
    /// Net amount of the monthly payroll.
    pub month_to_pay: Amount,
    /// The monthly payroll's deductions (alimony, writs, trade union dues, loans): the kind and the
    /// amount withheld (ст. 30 Закону «Про оплату праці»: the payslip shows every deduction with
    /// its basis).
    pub deductions: Vec<(String, Amount)>,
    /// The document rows behind [`EmployeeSums::deductions`], by index: the document and the row
    /// number in its `deductions`.
    pub deduction_rows: Vec<(Id, usize)>,
    /// The documents «Утримання з працівника» of [`EmployeeSums::deductions`], by index: the
    /// basis of each deduction ([`deduction_title`]).
    pub deduction_orders: Vec<Id>,
    /// The rows of `taxes` the taxes come from: the document and the row number.
    pub tax_rows: Vec<(Id, usize)>,
}

impl EmployeeSums {
    pub fn get(&self, c: Category) -> Amount {
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        self.by_category.get(&c).copied().unwrap_or(Amount::ZERO)
    }

    /// Accrued and payable (without the additional benefit).
    pub fn accrued(&self) -> Amount {
        self.by_category
            .iter()
            .filter(|(c, _)| **c != Category::Benefit)
            .map(|(_, a)| *a)
            .sum()
    }

    /// Deductions other than the taxes (alimony, writs, trade union dues, loans).
    pub fn other_deductions(&self) -> Amount {
        self.deductions.iter().map(|d| d.1).sum()
    }

    pub fn withheld(&self) -> Amount {
        self.pdfo + self.military_levy + self.other_deductions()
    }

    pub fn to_pay(&self) -> Amount {
        self.separate_to_pay + self.month_to_pay
    }
}

/// A deduction's title on a payslip and on the notice of the amounts at dismissal: the kind and the
/// basis, as in «Аліменти (частка заробітку) — Виконавчий лист № 2-761/26 від 10.11.2026 (УТ-000001
/// від 01.12.2026)». Under ст. 110 КЗпП the employer informs the employee of the «розміри і
/// підстави відрахувань та утримань із заробітної плати» at every payment.
pub fn deduction_title(ctx: &ReadCtx<'_>, kind: &str, order: &Id) -> Result<String> {
    let mut title = crate::payroll::documents::deduction_order::DEDUCTION_KINDS
        .iter()
        .find(|(c, _)| *c == kind)
        .map(|(_, n)| n.to_string())
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        .unwrap_or_else(|| "Утримання".to_string());
    let Some(d) = ctx.document_opt(order)? else {
        return Ok(title);
    };
    let h = &d.header;
    let f = DeductionOrderHeader::F;
    // A blank field prints as empty text.
    let mut basis = h.read_or_default(f.basis)?.trim().to_string();
    let number = h.read_or_default(f.basis_number)?.trim().to_string();
    if !number.is_empty() {
        if !basis.is_empty() {
            basis.push(' ');
        }
        basis.push_str(&format!("№ {number}"));
    }
    if let Some(date) = h.read(f.basis_date)? {
        if !basis.is_empty() {
            basis.push(' ');
        }
        basis.push_str(&format!("від {}", kernel::format_date_ua(date)));
    }
    let issued = h.read_or_default(f.issued_by)?.trim().to_string();
    if !issued.is_empty() {
        if !basis.is_empty() {
            basis.push_str(", ");
        }
        basis.push_str(&issued);
    }
    if !basis.is_empty() {
        title.push_str(" — ");
        title.push_str(&basis);
    }
    title.push_str(&format!(
        " ({} від {})",
        d.number,
        kernel::format_date_ua(d.date)
    ));
    Ok(title)
}

/// The month of a payroll document: the `period` field, else the month of its date.
pub fn month_of(doc: &Document) -> Result<Period> {
    Ok(doc_period(doc)?.unwrap_or_else(|| Period::of(doc.date)))
}

/// Accruals and withholdings by employee of the documents (monthly payrolls and separate
/// accrual documents).
pub fn gather(kinds: &Kinds, docs: &[Document]) -> Result<BTreeMap<Id, EmployeeSums>> {
    let mut out: BTreeMap<Id, EmployeeSums> = BTreeMap::new();
    for doc in docs {
        let month = month_of(doc)?;
        for (i, row) in doc
            .rows(crate::payroll::calc::T_ACCRUALS)
            .iter()
            .enumerate()
        {
            let Some(r) = AccrualRow::from_row(row, month)? else {
                continue;
            };
            let e = out.entry(r.employee).or_default();
            let c = category(kinds, &r.kind);
            *e.by_category.entry(c).or_insert(Amount::ZERO) += r.amount;
            match kinds.get(&r.kind).map(|k| k.method) {
                Some(Method::Salary) => e.worked_days += r.days,
                Some(Method::AdvanceOffset) => e.worked_days -= r.days,
                _ => {}
            }
            e.lines.push(Line {
                kind: r.kind,
                kind_name: kinds
                    .get(&r.kind)
                    .map(|k| k.name.clone())
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                    // checked when posted)
                    .unwrap_or_default(),
                category: c,
                action: r.action,
                from: r.from,
                to: r.to,
                days: r.days,
                amount: r.amount,
                rows: vec![(doc.id, i)],
            });
        }
        let monthly = doc.doc_type == ACCRUAL_DOC;
        for (i, r) in doc
            .rows(crate::payroll::calc::T_DEDUCTIONS)
            .iter()
            .enumerate()
        {
            let Some(l) = crate::payroll::calc::deductions::DeductionLine::from_row(r)? else {
                continue;
            };
            if l.withheld.is_zero() {
                continue;
            }
            let label = crate::payroll::documents::deduction_order::DEDUCTION_KINDS
                .iter()
                .find(|(c, _)| *c == l.kind)
                .map(|(_, n)| n.to_string())
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                .unwrap_or_else(|| "Утримання".to_string());
            let e = out.entry(l.employee).or_default();
            e.deductions.push((label, l.withheld));
            e.deduction_rows.push((doc.id, i));
            e.deduction_orders.push(l.order);
        }
        for (i, t) in doc.rows(T_TAXES).iter().enumerate() {
            let t = TaxSums::read(t)?;
            let Some(emp) = t.employee else {
                continue;
            };
            let e = out.entry(emp.id()).or_default();
            e.tax_rows.push((doc.id, i));
            e.pdfo += t.pdfo;
            e.military_levy += t.military_levy;
            e.psp += t.psp;
            e.esv += t.esv;
            if monthly {
                e.month_to_pay += t.to_pay;
            } else {
                e.separate_to_pay += t.to_pay;
            }
        }
    }
    Ok(out)
}

/// A tax row of a payroll document as the forms read it (the monthly payroll or a separate accrual:
/// [`T_TAXES`]); a missing amount is zero.
#[derive(DocFields, Debug, Clone, PartialEq)]
struct TaxSums {
    #[field(label = "Працівник")]
    employee: Option<Ref<kinds::Employee>>,
    #[field(label = "ПДФО", default)]
    pdfo: Amount,
    #[field(label = "Військовий збір", default)]
    military_levy: Amount,
    #[field(label = "ПСП", default)]
    psp: Amount,
    #[field(label = "ЄСВ", default)]
    esv: Amount,
    #[field(label = "До виплати", default)]
    to_pay: Amount,
}

/// The employee in the header of a personnel or payroll document.
#[derive(DocFields, Debug, Clone, PartialEq)]
struct EmployeeHeader {
    #[field(label = "Працівник")]
    employee: Option<Ref<kinds::Employee>>,
}

/// Posted separate accrual documents (first-half salary, vacations, dismissals) dated in a
/// month, without one document.
pub fn separate_docs(
    ctx: &ReadCtx<'_>,
    org: &Id,
    p: Period,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<Document>> {
    let types: Vec<String> = INTERIM_TYPES
        .iter()
        .filter(|t| ctx.app().document_meta(t).is_some())
        .map(|t| t.to_string())
        .collect();
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(types),
        from: Some(p.first_day()),
        to: Some(p.last_day()),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    Ok(docs
        .into_iter()
        .filter(|d| exclude.is_none_or(|x| d.id != x.id()))
        .collect())
}

/// The documents printed with a payroll document: the monthly payroll prints with the posted
/// separate accrual documents of its month (their income belongs on the month's sheet); a separate
/// accrual document prints alone.
pub fn docs_of(ctx: &ReadCtx<'_>, doc: &Document) -> Result<Vec<Document>> {
    let mut docs = vec![doc.clone()];
    if doc.doc_type == ACCRUAL_DOC {
        docs.extend(separate_docs(
            ctx,
            &doc.org,
            month_of(doc)?,
            Some(AnyDocRef(doc.id)),
        )?);
    }
    Ok(docs)
}

/// Employees of the sums ordered by name.
pub fn employees_by_name(
    ctx: &ReadCtx<'_>,
    ids: impl Iterator<Item = Id>,
) -> Result<Vec<Employee>> {
    let mut list = ids
        .map(|id| Employee::load(ctx, &id))
        .collect::<Result<Vec<_>>>()?;
    list.sort_by_cached_key(|a| (engine::catalog::uk_sort_key(&a.name), a.id));
    Ok(list)
}

/// `березень 2026 р.` → `за березень 2026 р.`; a range of months → `за період з … по …`.
pub fn period_caption(from: NaiveDate, to: NaiveDate) -> String {
    let (a, b) = (Period::of(from), Period::of(to));
    if a == b && from == a.first_day() && to == a.last_day() {
        format!("за {}", format::period(a))
    } else {
        format!("за період з {} по {}", format::date(from), format::date(to))
    }
}

pub(crate) fn employee_of(ctx: &ReadCtx<'_>, doc: &Document) -> Result<Employee> {
    let id = doc.header.read_req(EmployeeHeader::F.employee)?;
    Employee::load(ctx, &id.id())
}

/// Signatures under a calculation of the accounting department.
pub(crate) fn accountant_signatures(org: &Party) -> Value {
    json!([
        data::signature(
            "Розрахунок склав",
            "Бухгалтер",
            &engine::kernel::SignatoryName::BLANK
        ),
        data::signature("Перевірив", "Головний бухгалтер", &org.accountant_name),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    /// The orders and sheets of a ФОП are not signed «Директор»: a ФОП signs as
    /// «Фізична особа — підприємець» (ЦКУ ст. 50, 51).
    #[test]
    fn an_entrepreneur_signs_hr_orders_without_the_position_of_a_director() {
        let org = |signatory: &str| Party {
            kind: engine::print::PartyKind::Organization,
            person: Some(if signatory.starts_with("ФОП") {
                engine::print::PartyPerson::Entrepreneur
            } else {
                engine::print::PartyPerson::Legal
            }),
            director: "Тестова Олена Іванівна".into(),
            director_name: engine::kernel::SignatoryName::of("Олена ТЕСТОВА"),
            signatory: signatory.into(),
            ..Default::default()
        };
        let signer = |position: &str| HeadSigner {
            position: position.into(),
            name: engine::kernel::SignatoryName::of("Олена ТЕСТОВА"),
        };
        assert_eq!(
            HeadSigner::of(&org("ФОП Олена ТЕСТОВА")),
            signer("Фізична особа — підприємець")
        );
        assert_eq!(HeadSigner::of(&org("Олена ТЕСТОВА")), signer("Директор"));
        assert_eq!(
            head_signature(&org("Олена ТЕСТОВА")),
            signer("Директор").to_json()
        );
    }

    /// The column of the payroll sheet by the method and the flags of a kind, not by its code
    /// (the rule table).
    #[test]
    fn the_column_of_a_kind_goes_by_its_method_and_flags() {
        use crate::payroll::model::catalogs::accrual_kind::kind_codes as c;
        use crate::payroll::model::catalogs::accrual_kind::standard::{
            PER_DIEM_SEED, STANDARD_KINDS,
        };
        let seed = |code: &str| {
            STANDARD_KINDS
                .iter()
                .chain([&PER_DIEM_SEED])
                .find(|k| k.code == code)
                .map(|k| Category::of(k.method, k.bonus_period, k.tax_only))
                .unwrap()
        };
        let own = |m: Method| Category::of(m, None, false);
        // The pairs: a standard and an own indexation; a quarterly and an own quarterly bonus.
        assert_eq!(seed(c::INDEXATION), Category::Basic);
        assert_eq!(own(Method::Indexation), Category::Basic);
        assert_eq!(seed(c::BONUS_QUARTER), Category::Bonus);
        assert_eq!(
            Category::of(Method::Manual, Some(BonusPeriod::Quarter), false),
            Category::Bonus
        );
        // Covers every standard kind.
        let expected = [
            (c::SALARY, Category::Basic),
            (c::ADVANCE_OFFSET, Category::Basic),
            (c::MIN_WAGE_TOPUP, Category::Basic),
            (c::RECALC, Category::Basic),
            (c::INDEXATION, Category::Basic),
            (c::BONUS, Category::Bonus),
            (c::BONUS_QUARTER, Category::Bonus),
            (c::BONUS_YEAR, Category::Bonus),
            (c::BONUS_HOLIDAY, Category::Bonus),
            (c::VACATION, Category::Vacation),
            (c::VACATION_COMPENSATION, Category::Vacation),
            (c::SICK_EMPLOYER, Category::Sick),
            (c::SICK_PFU, Category::Sick),
            (c::MATERNITY, Category::Other),
            (c::GPH_FEE, Category::Other),
            (c::GIG_FEE, Category::Other),
            (c::OVERTIME, Category::Other),
            (c::NIGHT, Category::Other),
            (c::WEEKEND, Category::Other),
            (c::AVERAGE_OTHER, Category::Other),
            (c::SEVERANCE, Category::Other),
            (c::IDLE, Category::Other),
            (c::MATERIAL_AID, Category::Other),
            (c::PER_DIEM_EXCESS, Category::Benefit),
        ];
        for (code, column) in expected {
            assert_eq!(seed(code), column, "{code}");
        }
        // An own kind of every method prints like the standard one.
        assert_eq!(own(Method::Salary), Category::Basic);
        assert_eq!(own(Method::Topup), Category::Basic);
        assert_eq!(own(Method::Vacation), Category::Vacation);
        assert_eq!(own(Method::SickPfu), Category::Sick);
        assert_eq!(own(Method::Maternity), seed(c::MATERNITY));
        assert_eq!(own(Method::Manual), Category::Other);
        assert_eq!(Category::of(Method::Benefit, None, true), Category::Benefit);
    }

    #[test]
    fn dates_and_captions() {
        assert_eq!(date_quoted(d("2025-07-06")), "«06» липня 2025 р.");
        assert_eq!(date_quoted(d("2025-11-30")), "«30» листопада 2025 р.");
        assert_eq!(
            period_caption(d("2026-03-01"), d("2026-03-31")),
            "за березень 2026 р."
        );
        assert_eq!(
            period_caption(d("2026-01-01"), d("2026-03-31")),
            "за період з 01.01.2026 по 31.03.2026"
        );
        assert_eq!(rate_text("1".parse().unwrap()), "1");
        assert_eq!(rate_text("0.50".parse().unwrap()), "0,5");
        assert_eq!(hryvnias("12000".parse().unwrap()), "12 000,00 грн");
        assert_eq!(form_ref_489("П-5")[0], json!("Типова форма № П-5"));
        assert_eq!(form_ref_489("П-1")[0], json!("Форма № П-1"));
        assert_eq!(form_ref_489("П-4")[1], json!("(за зразком типової форми,"));
    }
}
