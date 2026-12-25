//! The data of a month's tax calculation ([`TaxCalc::build`]). The month's posted documents (the
//! monthly payroll, the separate accruals: vacation pay, dismissal, first half; and the civil-law
//! acts) give the rows of Д1 (ESV by person × category × month of action × accrual type) and of 4ДФ
//! (income, PDFO and military levy by person × income code). The month's payments give columns 3,
//! 4, 5 of 4ДФ, the paid income and the taxes withheld on payment (пп. 168.1.2 ПКУ); a salary paid
//! in term in the next month goes to the month it was accrued for ([`df_payment_month`]). A payment
//! pays every accrual document of its month, as «Заповнити» fills it ([`paid_columns`]).

use crate::hr::WorkRate;
use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use engine::core_catalogs::CounterpartyData;
use engine::prelude::*;
use engine::typed::{AnyDocRef, FieldId, Ref, TypedRow};
use kernel::{Percent, Rounding};

use crate::domain::count::Tally;
use crate::hr::Employee;
use crate::hr::PersonInfo;
use crate::hr::{AbsenceKind, Absences, Timeline};
use crate::payroll::calc::{ACCRUAL_DOC, AccrualRow, T_ESV, T_TAXES, accrual_rows, doc_period};
use crate::payroll::documents::gph_act::GPH_ACT;
use crate::payroll::documents::interim::INTERIM_TYPES;
use crate::payroll::documents::payroll_accrual::model::{EsvLine, TaxLine};
use crate::payroll::model::catalogs::accrual_kind::{Kinds, Method, Receipt};
use crate::payroll::model::income_feature::IncomeFeature;
use crate::payroll::regforms::paid::paid_columns;
pub use crate::payroll::regforms::paid::{df_payment_month, paid_in_term};
use crate::payroll::rules::notices::PayrollFormNotice;

/// Category, accrual type (КТН), row of section I and the cause of a Д1 row.
type D1Key = (String, String, String, Cause);

/// Why a Д1 row for an earlier month changes that month's wages. Порядок № 4 (ред. № 243), Д1:
/// «Внесення від'ємних значень сум нарахованої заробітної плати (нарахованого доходу) допускається
/// лише у разі відображення: сум перерахунків заробітку (доходу), що пов'язані з уточненням
/// кількості відпрацьованого часу у зв'язку з відпусткою, тимчасовою непрацездатністю, допомоги у
/// зв'язку з вагітністю та пологами, нарахованих у попередніх звітних (податкових) періодах;
/// сторнованих сум відпускних, допомоги з тимчасової непрацездатності та допомоги у зв'язку з
/// вагітністю та пологами …» (zakon.rada.gov.ua z0111-15, ред. від 17.07.2026). The variants are
/// ordered so that the time row comes first and takes the days of the month.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Cause {
    /// A recalculation of an earlier month's worked time by a vacation, sickness or maternity leave
    /// posted after that month's payroll (the source of the «Перерахунок минулих періодів» row is
    /// that absence document, `payroll::calc::retro`). A decrease stays negative.
    Time,
    /// Every other accrual. A decrease of an earlier month's wages (a salary order, an error found)
    /// is a row with КТН 3 and sums without a minus.
    Other,
}

impl Cause {
    /// The cause of an accrual row in the Д1 of a later month. A salary recalculation takes it from
    /// its source document. An indexation recalculation of a month whose salary is recalculated
    /// only by the time of such absences (`by_time`) has the same cause, because indexation follows
    /// the month's worked time (абз. 6 п. 4 Порядку № 1078), and so does the difference of a regular
    /// allowance, a part of the same wages.
    fn of(method: Method, source: Option<Id>, absences: &Absences, by_time: bool) -> Self {
        if matches!(method, Method::Indexation | Method::Allowance) && by_time {
            return Cause::Time;
        }
        if method != Method::Retro {
            return Cause::Other;
        }
        let kind = source.and_then(|s| absences.list.iter().find(|a| a.doc == s).map(|a| a.kind));
        match kind {
            Some(k) if Self::time_of(k) => Cause::Time,
            _ => Cause::Other,
        }
    }

    /// The absences whose worked-time recalculation the Порядок lets be negative: a vacation of any
    /// kind, a temporary disability, a maternity leave.
    fn time_of(kind: AbsenceKind) -> bool {
        match kind {
            AbsenceKind::PaidVacation
            | AbsenceKind::UnpaidVacation
            | AbsenceKind::UnpaidMandatory
            | AbsenceKind::ChildCare
            | AbsenceKind::Sick
            | AbsenceKind::Maternity => true,
            AbsenceKind::Suspension
            | AbsenceKind::Mobilization
            | AbsenceKind::MilitaryAverage
            | AbsenceKind::AveragePaid => false,
        }
    }
}

/// A row of annex Д1.
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the attributes of a person of a row of table 1 of the Розрахунок (citizenship, sex, main job, part time, disability…): independent columns of the form"
)]
pub struct D1Row {
    pub employee: Id,
    pub rnokpp: String,
    pub last_name: String,
    pub first_name: String,
    pub middle_name: String,
    pub citizen: bool,
    pub female: bool,
    pub category: String,
    pub accrual_type: String,
    pub action: Option<Period>,
    pub sick_days: u32,
    pub unpaid_days: u32,
    pub employed_days: u32,
    pub maternity_days: u32,
    pub accrued: Amount,
    pub within_max: Amount,
    pub min_add: Amount,
    pub esv: Amount,
    /// Графа 21: the main place of work (`EmploymentType::is_main_place`).
    pub main: bool,
    pub part_time: bool,
    /// The rate of the ESV of the row (22 %, 8,41 %).
    pub rate: Percent,
    /// The row's ESV is at the rate of ч. 13 ст. 8 Закону № 2464-VI (a working person with a
    /// disability): the norm `payroll.esv_rate_disabled` of its month of action.
    pub disabled: bool,
    /// Row of section I (`1.1`…`1.5`).
    pub esv_row: String,
    /// Дія Сіті preferential income of the row (wages, gig fee) within `accrued`.
    pub pref: Amount,
    /// The row carries the minimum contribution for a specialist of a Дія Сіті resident (ч. 14¹
    /// ст. 8 Закону № 2464-VI): графа 17 holds the minimum wage, графа 20 the minimum contribution.
    pub diia: bool,
    /// A row without sums: the person is in labour relations in the month, but nothing was accrued.
    /// It holds only the category, the days in labour relations and the days without pay; графи 16,
    /// 17, 18, 20 stay empty ([`days_only_rows`]).
    pub days_only: bool,
}

/// Д1 графа 09, код типу нарахувань 3: the payer decreased the ESV of an earlier period. The row is
/// outside рядки 1–3 of розділ I and gives рядок 6.1.
pub const DECREASE_KTN: &str = "3";

impl D1Row {
    /// A row of КТН 3: its sums are positive and decrease the ESV of the month.
    pub fn is_decrease(&self) -> bool {
        self.accrual_type == DECREASE_KTN
    }

    /// The ESV of the row as it changes the ESV charged in the month: negative for КТН 3.
    pub fn signed_esv(&self) -> Amount {
        if self.is_decrease() {
            -self.esv
        } else {
            self.esv
        }
    }

    /// The base within the maximum, signed by its effect on the month's base: negative for КТН 3.
    pub fn signed_within(&self) -> Amount {
        if self.is_decrease() {
            -self.within_max
        } else {
            self.within_max
        }
    }

    /// The minimum-base addition, signed by its effect on the month's base: negative for КТН 3.
    pub fn signed_min_add(&self) -> Amount {
        if self.is_decrease() {
            -self.min_add
        } else {
            self.min_add
        }
    }
}

/// ESV of a record and a month of action summed over the documents of the month.
#[derive(Debug, Clone, Copy)]
struct EsvAcc {
    delta: Amount,
    min_add: Amount,
    /// How much the report's documents change the month's addition up to the minimum wage (Д1 графа
    /// 18 of a past month holds the change, not the new addition).
    min_change: Amount,
    esv: Amount,
    rate: Percent,
    /// A document charged the Дія Сіті minimum contribution (the note of its ESV line).
    diia: bool,
}

/// Splits Д1 for a Дія Сіті record whose ESV is the minimum contribution. The other ESV-able income
/// (sick pay, a separate row by its category, Порядок № 4, Д1 графа 16) keeps its own base and ESV
/// at the line's rate; the preferential rows get the rest of the effective base (the minimum wage)
/// and of the ESV (the minimum contribution). Returns the rows' base within the maximum and ESV,
/// and the row that takes the minimum-base addition.
fn diia_d1_split(
    acc: &EsvAcc,
    weights: &[Amount],
    prefs: &[Amount],
) -> (Vec<Amount>, Vec<Amount>, usize) {
    let mut left = (acc.delta - acc.min_add).max_of(Amount::ZERO);
    let np_within: Vec<Amount> = weights
        .iter()
        .zip(prefs)
        .map(|(w, p)| {
            let x = (*w - *p).max_of(Amount::ZERO).min_of(left);
            left -= x;
            x
        })
        .collect();
    let pref_within = allocate(left, prefs);
    let np_esv: Vec<Amount> = np_within
        .iter()
        .map(|w| w.percent(acc.rate, Rounding::Kopeck))
        .collect();
    let main = (0..prefs.len())
        .max_by_key(|i| (prefs[*i], std::cmp::Reverse(*i)))
        .unwrap_or(0); // saturate: a cell of the form for a key without amounts is 0: the books have nothing for it
    let mut bases = pref_within.clone();
    bases[main] += acc.min_add;
    let pref_esv = allocate(acc.esv - np_esv.iter().copied().sum::<Amount>(), &bases);
    let within = np_within
        .iter()
        .zip(&pref_within)
        .map(|(a, b)| *a + *b)
        .collect();
    let esv = np_esv.iter().zip(&pref_esv).map(|(a, b)| *a + *b).collect();
    (within, esv, main)
}

/// The Д1 row of an accrual, from the section I row of its kind. Sick pay at the employer's expense
/// (рядок 1.3) and at the Pension Fund's expense (рядок 1.4) is one temporary disability benefit
/// with one category (29 / 36) and one day count (графа 12), so it makes one Д1 row for the month
/// (Порядок № 4, Д1: «Суми виплат, нараховані за дні тимчасової непрацездатності … відображаються в
/// окремих рядках з кодами категорій застрахованої особи»; Д1 has no column for the source of the
/// money) **(unverified:** практику ДПС**)**.
pub fn d1_row_group(esv_row: &str) -> String {
    match esv_row {
        "1.4" => "1.3".to_string(),
        other => other.to_string(),
    }
}

/// A row of annex 4ДФ.
#[derive(Debug, Clone, PartialEq)]
pub struct DfRow {
    pub employee: Id,
    pub rnokpp: String,
    pub income_code: IncomeFeature,
    pub accrued: Amount,
    pub paid: Amount,
    pub pdfo_accrued: Amount,
    pub pdfo_paid: Amount,
    pub ml_accrued: Amount,
    pub ml_paid: Amount,
    pub hired: Option<NaiveDate>,
    pub dismissed: Option<NaiveDate>,
    pub psp_code: String,
}

impl DfRow {
    pub(super) fn new(employee: Id, rnokpp: &str, income_code: IncomeFeature) -> Self {
        DfRow {
            employee,
            rnokpp: rnokpp.to_string(),
            income_code,
            accrued: Amount::ZERO,
            paid: Amount::ZERO,
            pdfo_accrued: Amount::ZERO,
            pdfo_paid: Amount::ZERO,
            ml_accrued: Amount::ZERO,
            ml_paid: Amount::ZERO,
            hired: None,
            dismissed: None,
            psp_code: String::new(),
        }
    }
}

/// A person's ЄСВ rate in force on `date` (ч. 5, 13 ст. 8 Закону № 2464-VI): the norm
/// `payroll.esv_rate_disabled` for a person with a disability, otherwise `esv_rate`.
fn esv_rate_of(ctx: &dyn PostingReads, date: NaiveDate, disabled: bool) -> Result<Percent> {
    if disabled {
        crate::payroll::model::norms::ESV_RATE_DISABLED.on(ctx, date)
    } else {
        // Before 01.01.2016 not in force: the payroll of those periods is refused.
        engine::norms::keys::ESV_RATE
            .on(ctx, date)?
            .ok_or_else(|| Error::business(engine::norms::keys::PAYROLL_BEFORE_2016))
    }
}

/// An individual in Д1 with no «Стать» on the card counts as a man, and the export is rejected.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SexUnset {
    pub name: String,
    /// The individual's card, which the notice links to.
    pub person: Id,
}

/// The notices about individuals without «Стать» (`payroll.person_sex_unknown`), one per individual
/// with a link to the card. `rows` says where the form uses the sex («У Д1 (графа 06)»).
pub fn sex_notices(unset: &[SexUnset], rows: &str) -> Vec<engine::notice::Notice> {
    use crate::payroll::rules::notices::PayrollNotice;
    let mut seen = std::collections::BTreeSet::new();
    unset
        .iter()
        .filter(|u| seen.insert(u.person))
        .map(|u| {
            engine::notice::Notice::new(
                PayrollNotice::PersonSexUnknown,
                format!(
                    "Стать невідома: у картці фізичної особи «{}» не вказано стать, а РНОКПП немає або він не проходить перевірку контрольної цифри. {rows} стать обов'язкова, вигадувати її не можна. Заповніть «Стать» у картці і сформуйте розрахунок знову",
                    u.name
                ),
            )
            .link(engine::Link::Catalog {
                catalog_type: engine::people::PERSON.to_string(),
                id: u.person,
            })
        })
        .collect()
}

/// The data of J0500111 for a month.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TaxCalc {
    /// Section I of the return, рядки 1.1–1.5: the month's ESV-able accruals by the row of their
    /// kind (`esvRow`). Sick pay from both sources makes one Д1 row ([`d1_row_group`]), so рядки
    /// 1.3 і 1.4 come from here, not from the Д1 rows.
    pub section1: BTreeMap<String, Amount>,
    pub d1: Vec<D1Row>,
    pub df: Vec<DfRow>,
    /// The month's ЄСВ rate of ч. 5 ст. 8 Закону № 2464-VI (`esv_rate`), for the ESV that the
    /// Pension Fund did not receive because of the preferential rate (п. 9-7 розд. VIII).
    pub esv_rate: Percent,
    /// Average number of staff (рядок 091, [`crate::hr::queries::headcount`]).
    pub average_staff: i64,
    pub average_staff_disabled: i64,
    /// Persons with wages accrued in the month (рядок 092; J0500110 — рядок 103).
    pub wage_persons: i64,
    /// Of them women and men (J0500110 рядки 106, 107).
    pub wage_women: i64,
    pub wage_men: i64,
    /// Д1 individuals whose card has no sex; the form warns about them ([`sex_notices`]).
    pub sex_unset: Vec<SexUnset>,
    /// Staff on the list on the last day of the month (J0500110 рядок 102).
    pub staff_on_last_day: i64,
    /// No monthly payroll of the month is posted: a Д1 of rows without sums only may mean the
    /// payroll was forgotten (the form warns).
    pub payroll_missing: bool,
    /// The 4ДФ notices: about income outside the payroll ([`other_income_rows`]: a warning for a
    /// ФОП without confirmation of registration, п. 177.8 ПКУ; an error for an individual without a
    /// РНОКПП, because the row cannot be filed), and about the paid and transferred columns.
    pub df_notices: Vec<engine::notice::Notice>,
}

/// The social tax benefit code in 4ДФ графа 9 (01: 100 %, 02: 150 %, 03: 200 %, 04: на дітей;
/// unverified against the filing procedure of № 4 у ред. № 243).
pub fn psp_code(kind: &str) -> &'static str {
    match crate::payroll::domain::rules::PspSize::of_code(kind) {
        crate::payroll::domain::rules::PspSize::Basic => "01",
        crate::payroll::domain::rules::PspSize::Children => "04",
        crate::payroll::domain::rules::PspSize::Children150
        | crate::payroll::domain::rules::PspSize::P150 => "02",
        crate::payroll::domain::rules::PspSize::P200 => "03",
    }
}

pub(super) fn posted(
    ctx: &ReadCtx<'_>,
    org: &Id,
    types: &[&str],
    p: Period,
) -> Result<Vec<Document>> {
    let types: Vec<String> = types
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
    Ok(docs)
}

/// The accrual documents of a month: the monthly payroll of the month, the separate accruals
/// and the civil-law acts dated in it.
pub fn month_documents(ctx: &ReadCtx<'_>, org: &Id, p: Period) -> Result<Vec<Document>> {
    let mut types = vec![ACCRUAL_DOC, GPH_ACT];
    types.extend(INTERIM_TYPES.iter().copied());
    let mut out = Vec::new();
    for d in posted(ctx, org, &types, p)? {
        if d.doc_type != ACCRUAL_DOC || doc_period(&d)? == Some(p) {
            out.push(d);
        }
    }
    Ok(out)
}

/// A payroll document row's amount by its field: zero if blank, an error naming the field if
/// damaged.
pub(super) fn amount_of(r: &Row, field: FieldId<Amount, impl Sized>) -> Result<Amount> {
    r.read_or_default(field)
}

impl TaxCalc {
    /// Builds the data of the month from the posted documents.
    pub fn build(ctx: &ReadCtx<'_>, org: &Id, p: Period) -> Result<Self> {
        let kinds = Kinds::load(ctx)?;
        let absences = Absences::load(ctx, org, None)?;
        let docs = month_documents(ctx, org, p)?;
        let mut employees: BTreeMap<Id, (Employee, PersonInfo, Timeline)> = BTreeMap::new();
        let load =
            |id: &Id, map: &mut BTreeMap<Id, (Employee, PersonInfo, Timeline)>| -> Result<()> {
                if !map.contains_key(id) {
                    let e = Employee::load(ctx, id)?;
                    let info = PersonInfo::of(ctx, &e)?;
                    let tl = Timeline::load(ctx, org, &e)?;
                    map.insert(*id, (e, info, tl));
                }
                Ok(())
            };
        // 4ДФ: accrued income and taxes by (employee, income code)
        let mut df: BTreeMap<(Id, IncomeFeature), DfRow> = BTreeMap::new();
        // Д1: accruals by (employee, action, category, accrual type)
        let mut d1_amounts: BTreeMap<(Id, Period), BTreeMap<D1Key, Amount>> = BTreeMap::new();
        // Past months with a difference for lower-paid work: their rows carry no days in labour
        // relations, because the report of that month stated them.
        let mut no_days_months: BTreeSet<(Id, Period)> = BTreeSet::new();
        // Дія Сіті preferential part of the Д1 amounts and of the 4ДФ income
        let mut d1_pref: BTreeMap<(Id, Period), BTreeMap<D1Key, Amount>> = BTreeMap::new();
        let mut df_pref: BTreeMap<(Id, IncomeFeature), Amount> = BTreeMap::new();
        let mut esv_lines: BTreeMap<(Id, Period), EsvAcc> = BTreeMap::new();
        let mut psp_kind: BTreeMap<Id, String> = BTreeMap::new();
        let mut section1: BTreeMap<String, Amount> = BTreeMap::new();
        // Earlier months whose salary is recalculated only by the time of a vacation, sickness or
        // maternity leave (and so is their indexation).
        let mut recalc_causes: BTreeMap<(Id, Period), BTreeSet<Cause>> = BTreeMap::new();
        // A document's month is its period, or else the report's period.
        // saturate: the action period of a document that names none is the month of the form or of
        // the document (the register's rule)
        let month_of = |d: &Document| -> Result<Period> { Ok(doc_period(d)?.unwrap_or(p)) };
        for d in &docs {
            for r in accrual_rows(d, month_of(d)?)? {
                if let Some(k) = kinds.get(&r.kind)
                    && k.method == Method::Retro
                    && r.esv_period() < p
                {
                    recalc_causes
                        .entry((r.employee, r.esv_period()))
                        .or_default()
                        .insert(Cause::of(k.method, r.source, &absences, false));
                }
            }
        }
        let by_time = |e: Id, m: Period| {
            recalc_causes
                .get(&(e, m))
                .is_some_and(|c| c.iter().all(|x| *x == Cause::Time))
        };
        for d in &docs {
            let month = month_of(d)?;
            let rows: Vec<AccrualRow> = accrual_rows(d, month)?;
            let mut rates_cache = None;
            for r in &rows {
                let Some(k) = kinds.get(&r.kind) else {
                    continue;
                };
                load(&r.employee, &mut employees)?;
                let (emp, info, _) = &employees[&r.employee];
                let pref = k.diia_preferential && crate::payroll::queries::diia::is_specialist(emp);
                if pref && (k.pdfo || k.military_levy) {
                    *df_pref
                        .entry((r.employee, k.income_feature))
                        .or_insert(Amount::ZERO) += r.amount;
                }
                if k.annual_exempt {
                    // нецільова матеріальна допомога: the exempt part under code 169, the
                    // taxable excess under the kind's code (ПКУ пп. 170.7.3)
                    for (code, amount) in df_parts(k, r) {
                        df.entry((r.employee, code))
                            .or_insert_with(|| DfRow::new(r.employee, &info.rnokpp, code))
                            .accrued += amount;
                    }
                } else if k.pdfo || k.military_levy || k.income_feature == IncomeFeature::MATERNITY
                {
                    let rates = if let Some(r) = &rates_cache {
                        r
                    } else {
                        rates_cache
                            .insert(crate::payroll::model::rates::Rates::on(ctx, p.first_day())?)
                    };
                    let mut sums = crate::payroll::calc::taxes::IncomeSums::default();
                    sums.add(k, r, rates);
                    let e = df
                        .entry((r.employee, k.income_feature))
                        .or_insert_with(|| DfRow::new(r.employee, &info.rnokpp, k.income_feature));
                    let accrued = if k.pdfo { sums.pdfo_base } else { r.amount };
                    e.accrued += accrued;
                    // Income the employee already has (per diem above the norm, income in kind) is
                    // paid when accrued: графа 3 = графа 3а, with the coefficient of п. 164.5 (ЗІР
                    // 103.25 № 44672).
                    if k.receipt() != Receipt::Payroll {
                        e.paid += accrued;
                    }
                }
                if k.esv {
                    // Порядок № 4 (ред. № 243), Д1 графа 09: «Суми, нараховані за дні щорічних та
                    // додаткових відпусток, вносяться до графи 16 … із зазначенням відповідного
                    // місяця лише в сумі, що припадає на дні відпустки у цьому місяці, з кодом типу
                    // нарахувань 10». So every vacation pay, the days of the accrual month
                    // included, has a КТН 10 row of its own (the criterion is the kind of payment,
                    // not the month it belongs to), and the parts for the next months are rows of
                    // those months. КТН 1 is винагорода за роботу, строк виконання якої перевищує
                    // календарний місяць (ч. 2 ст. 7 Закону № 2464-VI), and a wage accrued after a
                    // dismissal (set below, on the finished row). Another back-dated wage is in the
                    // row of the accrual month (`esv_period`, no КТН). Sick pay of earlier months
                    // makes rows of those months with КЗО 29 / 36 and no КТН. The change of the
                    // difference up to the minimum wage of such a month gets its own row with КТН
                    // 13 (below).
                    let month = r.esv_period();
                    // КТН 1 also covers the pay «після звільнення … згідно з рішенням суду —
                    // середню заробітну плату за вимушений прогул» (Порядок № 4, перелік КТН,
                    // код 1) and, by the same «зазначений порядок» of абз. 2 ч. 2 ст. 7 Закону
                    // № 2464-VI, the difference for lower-paid work (the accepted method,
                    // unverified).
                    let ktn = if k.method == Method::Vacation {
                        "10".to_string()
                    } else if month < p && k.method.esv_by_months() {
                        "1".to_string()
                    } else {
                        String::new()
                    };
                    if month < p && k.method == Method::LowerPaidDifference {
                        no_days_months.insert((r.employee, month));
                    }
                    let disabled = info.disabled_on(emp, month.last_day());
                    *section1.entry(k.esv_row.clone()).or_insert(Amount::ZERO) += r.amount;
                    // A recalculation of an earlier month's time by a vacation, sickness or
                    // maternity leave is a row of its own.
                    let cause = if month < p {
                        Cause::of(k.method, r.source, &absences, by_time(r.employee, month))
                    } else {
                        Cause::Other
                    };
                    let key = (
                        k.zo_category_for(disabled),
                        ktn,
                        d1_row_group(&k.esv_row),
                        cause,
                    );
                    if pref {
                        *d1_pref
                            .entry((r.employee, month))
                            .or_default()
                            .entry(key.clone())
                            .or_insert(Amount::ZERO) += r.amount;
                    }
                    *d1_amounts
                        .entry((r.employee, month))
                        .or_default()
                        .entry(key)
                        .or_insert(Amount::ZERO) += r.amount;
                }
            }
            // The document's withholdings by employee and by the income features it posted.
            let posted =
                crate::payroll::registers::payroll_taxes::posted_parts(ctx, org, AnyDocRef(d.id))?;
            for t in d.rows(T_TAXES) {
                let tf = TaxLine::F;
                let Some(emp) = t.read(tf.employee)?.map(|e| e.id()) else {
                    continue;
                };
                let (pdfo, ml) = (amount_of(t, tf.pdfo)?, amount_of(t, tf.military_levy)?);
                let kind = t.read_or_default(tf.psp_kind)?;
                if !kind.is_empty() && amount_of(t, tf.psp)?.is_positive() {
                    psp_kind.insert(emp, kind);
                }
                // The parts of the employee's taxes by income feature that the document posted
                // (what was withheld, not a recalculation from today's cards and norms). If nothing
                // was posted for the employee, the taxes count as taxes on the wages.
                let parts = posted
                    .get(&emp)
                    .cloned()
                    .unwrap_or_else(|| crate::payroll::domain::rules::pdfo_by_code(&[], pdfo, ml));
                for (f, part) in parts.iter() {
                    let e = df.entry((emp, f)).or_insert_with(|| DfRow::new(emp, "", f));
                    e.pdfo_accrued += part.pdfo;
                    e.ml_accrued += part.military_levy;
                }
            }
            for e in d.rows(T_ESV) {
                let ef = EsvLine::F;
                let (Some(emp), Some(action)) = (
                    e.read(ef.employee)?.map(|e| e.id()),
                    e.read(ef.action_period)?,
                ) else {
                    continue;
                };
                // The rate the calculation wrote. A line without one takes the employee's rate from
                // the norm of the month of action (ч. 5, 13 ст. 8 Закону № 2464-VI).
                let rate = match e.read(ef.rate_percent)? {
                    Some(rate) => rate,
                    None => {
                        load(&emp, &mut employees)?;
                        let (emp_v, info, _) = &employees[&emp];
                        let disabled = info.disabled_on(emp_v, action.last_day());
                        esv_rate_of(ctx, action.first_day(), disabled)?
                    }
                };
                let delta = if e.contains_key(ef.base_delta.name()) {
                    amount_of(e, ef.base_delta)?
                } else {
                    amount_of(e, ef.total_base)? - prev_eff(ctx, org, Ref::new(emp), action, d)?
                };
                // The addition before this document: the effective base before it minus the month's
                // accruals before it (`accrued` counts all documents, `base` this one).
                let prev_min = ((amount_of(e, ef.total_base)? - delta)
                    - (amount_of(e, ef.accrued)? - amount_of(e, ef.base)?).max_of(Amount::ZERO))
                .max_of(Amount::ZERO);
                let x = esv_lines.entry((emp, action)).or_insert(EsvAcc {
                    delta: Amount::ZERO,
                    min_add: Amount::ZERO,
                    min_change: Amount::ZERO,
                    esv: Amount::ZERO,
                    rate,
                    diia: false,
                });
                x.delta += delta;
                x.min_add += amount_of(e, ef.min_add)?;
                x.min_change += amount_of(e, ef.min_add)? - prev_min;
                x.esv += amount_of(e, ef.esv)?;
                x.rate = rate;
                x.diia |=
                    e.read(ef.note)?.as_deref() == Some(crate::payroll::queries::diia::ESV_NOTE);
            }
        }
        // The Д1 rows, and the indexes of the rows that recalculate an earlier month's time.
        let mut d1 = Vec::new();
        let mut time_rows: BTreeSet<usize> = BTreeSet::new();
        let mut disabled_rates: BTreeMap<Period, Percent> = BTreeMap::new();
        for ((emp_id, action), acc) in &esv_lines {
            let (delta, min_add, esv, rate) = (&acc.delta, &acc.min_add, &acc.esv, &acc.rate);
            let min_change = acc.min_change;
            // Per ч. 13 ст. 8 Закону № 2464-VI, the row takes the rate for a person with a
            // disability in force in its month of action (the row's data, not a number of the law).
            let disabled_rate = match disabled_rates.get(action) {
                Some(r) => *r,
                None => {
                    let r = esv_rate_of(ctx, action.first_day(), true)?;
                    disabled_rates.insert(*action, r);
                    r
                }
            };
            let row_disabled = *rate == disabled_rate;
            load(emp_id, &mut employees)?;
            let (emp, info, tl) = &employees[emp_id];
            let amounts = d1_amounts
                .get(&(*emp_id, *action))
                .cloned()
                .unwrap_or_default(); // saturate: a cell of the form for a key without amounts is 0: the books have nothing for it
            let mut keys: Vec<D1Key> = amounts.keys().cloned().collect();
            if keys.is_empty() {
                let disabled = info.disabled_on(emp, action.last_day());
                keys.push((
                    if disabled { "2" } else { "1" }.into(),
                    String::new(),
                    "1.1".into(),
                    Cause::Other,
                ));
            }
            let mut weights: Vec<Amount> = keys
                .iter()
                // saturate: the books have nothing for this key, so its cell in the form is 0
                .map(|k| amounts.get(k).copied().unwrap_or(Amount::ZERO))
                .collect();
            let mut prefs: Vec<Amount> = keys
                .iter()
                .map(|k| {
                    d1_pref
                        .get(&(*emp_id, *action))
                        .and_then(|m| m.get(k))
                        .copied()
                        // saturate: the books have nothing for this key, so its cell in the form is 0
                        .unwrap_or(Amount::ZERO)
                })
                .collect();
            let diia = acc.diia && prefs.iter().any(|p| p.is_positive());
            // A storno of a past month's vacation pay (a negative КТН 10 row). That row keeps the
            // storno, and the addition up to the minimum wage that the storno made necessary gets
            // its own row with КТН 14 (Порядок № 4, перелік КТН, код 14: «сума різниці між розміром
            // мінімальної заробітної плати та фактично нарахованої заробітної плати … у зв'язку зі
            // сторнуванням»). That row has only графи 18 and 20: the change of the effective base
            // less the storno, never more than the month's addition.
            let storno: Amount = keys
                .iter()
                .zip(&weights)
                .filter(|((_, t, _, _), w)| t == "10" && w.is_negative())
                .map(|(_, w)| *w)
                .sum();
            let ktn14 = if !diia && *action < p && storno.is_negative() && min_add.is_positive() {
                let add = (*delta - weights.iter().copied().sum::<Amount>())
                    .min_of(*min_add)
                    .max_of(Amount::ZERO);
                add.is_positive().then_some(add)
            } else {
                None
            };
            // A benefit accrued for a past month changes that month's difference up to the minimum
            // wage: a КТН 13 row ([`super::ktn13`]).
            let ktn13 = (ktn14.is_none() && !diia && *action < p)
                .then(|| super::ktn13::benefit_row(&keys, &weights, min_change))
                .flatten();
            let (within, esvs, main) = if ktn13.is_some() {
                super::ktn13::split(*delta, min_change, *esv, *rate, &weights)
            } else if let Some(add) = ktn14 {
                let esv14 = (kernel::Exact::from(add) * *rate).round(kernel::Rounding::Kopeck);
                let mut esvs = allocate(*esv - esv14, &weights);
                esvs.push(esv14);
                let mut within = weights.clone();
                within.push(Amount::ZERO);
                (within, esvs, keys.len())
            } else if diia {
                diia_d1_split(acc, &weights, &prefs)
            } else {
                // A past month: the change of its addition, not the new one.
                let within_total = *delta - min_change;
                let within = allocate(within_total, &weights);
                // The minimum-base addition goes with the wage row (category 1/2 without КТН). That
                // of the reporting month then gets a КТН 13 row of its own
                // ([`super::ktn13::split_reporting_month`]).
                let main = keys
                    .iter()
                    .position(|(c, t, _, _)| (c == "1" || c == "2") && t.is_empty())
                    .unwrap_or(0); // saturate: a cell of the form for a key without amounts is 0: the books have nothing for it
                let mut bases: Vec<Amount> = within.clone();
                bases[main] += min_change;
                let esvs = allocate(*esv, &bases);
                (within, esvs, main)
            };
            if ktn14.is_some() {
                let (category, _, row, _) = keys[0].clone();
                keys.push((category, "14".into(), row, Cause::Other));
                weights.push(Amount::ZERO);
                prefs.push(Amount::ZERO);
            }
            if let Some(benefit) = ktn13 {
                let (category, _, row, _) = keys[benefit].clone();
                keys.push((category, "13".into(), row, Cause::Other));
                weights.push(Amount::ZERO);
                prefs.push(Amount::ZERO);
            }
            // Порядок № 4, Д1: the days in labour relations are stated «лише в одному [рядку], а
            // саме у тому, у якому зазначаються дані про суми заробітної плати (за їх наявності)»,
            // that is, in the month's wage row (no КТН). A month with only vacation pay states them
            // in its first row (the month's vacation pay is a row of its own).
            let other_row = |c: &str| matches!(c, "42" | "43" | "29" | "36");
            // The storno of a past vacation and its КТН 14 row have no days: they were stated in
            // the report of that month.
            let no_days = |i: usize| {
                keys[i].1 == "14"
                    || keys[i].1 == "13"
                    || (keys[i].1 == "10" && weights[i].is_negative())
                    || (keys[i].1 == "1" && no_days_months.contains(&(*emp_id, *action)))
            };
            let days_row = keys
                .iter()
                .position(|(c, t, _, _)| (c == "1" || c == "2") && t.is_empty())
                .or_else(|| (0..keys.len()).find(|i| !other_row(&keys[*i].0) && !no_days(*i)));
            for (i, (category, ktn, row, cause)) in keys.iter().enumerate() {
                let (from, to) = (action.first_day(), action.last_day());
                // A КТН 13 row has no days: they are in the benefit row.
                let benefit_days = ktn != "13";
                let maternity_row = benefit_days && (category == "42" || category == "43");
                let sick_row = benefit_days && (category == "29" || category == "36");
                let days_here = days_row == Some(i);
                let employed = tl
                    .clip(from, to)
                    .iter()
                    .map(|(a, b, _)| crate::hr::calendar_days(*a, *b))
                    .sum();
                if *cause == Cause::Time {
                    time_rows.insert(d1.len());
                }
                d1.push(D1Row {
                    employee: *emp_id,
                    rnokpp: info.rnokpp.clone(),
                    last_name: info.last_name.clone(),
                    first_name: info.first_name.clone(),
                    middle_name: info.middle_name.clone(),
                    citizen: info.citizen_ua,
                    female: info.female_for_reports(),
                    category: category.clone(),
                    accrual_type: ktn.clone(),
                    action: Some(*action),
                    sick_days: if sick_row {
                        absences.days_of(emp_id, from, to, |k| k == AbsenceKind::Sick)
                    } else {
                        0
                    },
                    unpaid_days: if days_here {
                        absences.days_of(emp_id, from, to, AbsenceKind::is_unpaid_leave)
                    } else {
                        0
                    },
                    employed_days: if days_here { employed } else { 0 },
                    maternity_days: if maternity_row {
                        absences.days_of(emp_id, from, to, |k| k == AbsenceKind::Maternity)
                    } else {
                        0
                    },
                    accrued: weights[i],
                    within_max: within[i],
                    min_add: match ktn14 {
                        _ if i != main => Amount::ZERO,
                        Some(add) => add,
                        None => min_change,
                    },
                    esv: esvs[i],
                    main: emp.employment.is_main_place(),
                    part_time: part_time(emp, tl, *action),
                    rate: *rate,
                    disabled: row_disabled,
                    esv_row: row.clone(),
                    pref: prefs[i],
                    diia: diia && prefs[i].is_positive(),
                    days_only: false,
                });
            }
        }
        let days_only = days_only_rows(ctx, org, p, &d1, &absences)?;
        for r in &days_only {
            load(&r.employee, &mut employees)?;
        }
        d1.extend(days_only);
        // Дія Сіті: in a month that does not comply with the requirements, the step
        // `payroll.diia_city_check` charged the ordinary ESV (ч. 14¹ абз. 1, ч. 5 ст. 8 Закону
        // № 2464-VI; Порядок № 4, дод. 1: база коду 83 / 82 is «сума винагороди … у разі
        // невідповідності»). So the minimum-contribution rows get the actual base within the
        // maximum and the ESV surcharge. The surcharges of a closing made before the month's
        // documents changed are not used.
        if crate::payroll::queries::diia::compliance::computed_outdated(ctx, org, p)? {
            return Err(crate::payroll::queries::diia::compliance::outdated_error(p));
        }
        let surcharges = crate::payroll::queries::diia::compliance::month_surcharges(ctx, org, p)?;
        if !surcharges.is_empty() {
            let max_base = crate::payroll::model::rates::Rates::on(ctx, p.first_day())?.max_base;
            for (key, (_, esv_add, esv_base)) in &surcharges {
                // A storno changes the rows too: the minimum contribution above the ordinary ESV of
                // ч. 5 ст. 8.
                if esv_add.is_zero() {
                    continue;
                }
                let person: Vec<usize> = (0..d1.len())
                    .filter(|i| {
                        d1[*i].action == Some(p)
                            && employees[&d1[*i].employee].0.person_key() == *key
                    })
                    .collect();
                let rows: Vec<usize> = person.iter().copied().filter(|i| d1[*i].diia).collect();
                if rows.is_empty() {
                    continue;
                }
                let accrued: Amount = person.iter().map(|i| d1[*i].accrued).sum();
                let others: Amount = person
                    .iter()
                    .filter(|i| !d1[**i].diia)
                    .map(|i| d1[*i].within_max)
                    .sum();
                let base = (accrued.min_of(max_base) - others).max_of(Amount::ZERO);
                let within = allocate(
                    base,
                    &rows.iter().map(|i| d1[*i].accrued).collect::<Vec<_>>(),
                );
                // The addition up to the minimum wage of абз. 2 ч. 5 ст. 8 (the main place of work,
                // a full month) is how far the closing's ordinary base exceeds the actual one; the
                // employee's other rows (sick pay) keep their own base. The step writes the base
                // with every ESV surcharge (`month_surcharges`), so a surcharge without it is a
                // defect (no records of an earlier format remain).
                let Some(esv_base) = esv_base else {
                    return Err(Error::internal(
                        "донарахування ЄСВ Дія Сіті без звичайної бази ЄСВ",
                    ));
                };
                let min_add = (*esv_base - others - within.iter().copied().sum::<Amount>())
                    .max_of(Amount::ZERO);
                // Each row is charged at its own rate (`diia::surcharge_rate`: 8,41 % for the wages
                // of a person with a disability, 22 % for the gig fee), and the rounding difference
                // from the charged total goes to the largest row.
                let target = rows.iter().map(|i| d1[*i].esv).sum::<Amount>() + *esv_add;
                let big = (0..within.len()).max_by_key(|j| within[*j]);
                let mut esv: Vec<Amount> = rows
                    .iter()
                    .zip(&within)
                    .enumerate()
                    .map(|(j, (i, w))| {
                        let add = if Some(j) == big {
                            min_add
                        } else {
                            Amount::ZERO
                        };
                        (*w + add).percent(d1[*i].rate, Rounding::Kopeck)
                    })
                    .collect();
                let diff = target - esv.iter().copied().sum::<Amount>();
                if let Some(big) = big {
                    esv[big] += diff;
                }
                for (j, i) in rows.iter().enumerate() {
                    let r = &mut d1[*i];
                    r.within_max = within[j];
                    r.min_add = if Some(j) == big {
                        min_add
                    } else {
                        Amount::ZERO
                    };
                    r.esv = esv[j];
                }
            }
        }
        // The wages accrued after a dismissal are a row of the month they are for with КТН 1
        // (Порядок № 4, Д1 графа 09: «для осіб, яким після звільнення з роботи нараховано заробітну
        // плату (дохід) за відпрацьований час»). It has no days: they were stated in the report of
        // that month. The time of an absence entered late stays the row it was.
        for (i, r) in d1.iter_mut().enumerate() {
            let past = r.action.is_some_and(|a| a < p);
            let wage = matches!(r.category.as_str(), "1" | "2") && r.accrual_type.is_empty();
            if past
                && wage
                && r.accrued.is_positive()
                && !time_rows.contains(&i)
                && crate::payroll::calc::dismissed_before(&employees[&r.employee].2, p)
            {
                r.accrual_type = "1".to_string();
                r.employed_days = 0;
                r.unpaid_days = 0;
            }
        }
        // A decrease of an earlier month's wages (a recalculation that lowers that month's ESV
        // base, an error found by the payer) is a Д1 row of the corrected month with КТН 3 and sums
        // without a minus (Порядок № 4, Д1 графа 09: «3 — сума заробітної плати (доходу),
        // нарахована у попередніх звітних (податкових) періодах …, на яку … платником єдиного
        // внеску самостійно зменшено зайво нараховану суму єдиного внеску»; negative sums are
        // allowed only for the recalculations of vacation, sick and maternity pay, so the КТН 10
        // and КЗО 29 / 36 / 42 / 43 rows keep their sign). Розділ I: the row is not of the
        // reporting period (рядки 1–3 are «сума … графи 16 / 20 додатка Д1 … за звітний період»),
        // its ESV is рядок 6.1 («на підставі даних з графи 20 додатку Д1 … з кодом типу нарахувань
        // 3») and рядок 7 = 3 + 4 − 6. No days in labour relations: they were stated in the report
        // of that month.
        // A decrease of an earlier month's worked time by a vacation, sickness or maternity leave
        // posted after its payroll (the row of [`Cause::Time`], with the absence document as its
        // source) is the recalculation «пов'язан[а] з уточненням кількості відпрацьованого часу у
        // зв'язку з відпусткою, тимчасовою непрацездатністю, … вагітністю та пологами»: the
        // negative row without КТН that the Порядок allows. Every other decrease (a salary order,
        // an error) is КТН 3, also in a month that has sick or vacation pay (the cause of the row
        // decides, not the month's other rows).
        for (i, r) in d1.iter_mut().enumerate() {
            let past = r.action.is_some_and(|a| a < p);
            let other = matches!(r.category.as_str(), "29" | "36" | "42" | "43");
            if past
                && !other
                && r.accrual_type.is_empty()
                && r.accrued.is_negative()
                && !time_rows.contains(&i)
            {
                *section1.entry(r.esv_row.clone()).or_insert(Amount::ZERO) -= r.accrued;
                r.accrual_type = DECREASE_KTN.to_string();
                r.accrued = -r.accrued;
                r.within_max = -r.within_max;
                r.min_add = -r.min_add;
                r.esv = -r.esv;
                r.pref = -r.pref;
                r.employed_days = 0;
                r.unpaid_days = 0;
            }
        }
        super::ktn13::split_reporting_month(&mut d1, p);
        d1.sort_by_cached_key(|r| {
            (
                engine::catalog::uk_sort_key(&r.last_name),
                engine::catalog::uk_sort_key(&r.first_name),
                r.rnokpp.clone(),
                r.action,
                r.category.clone(),
                r.accrual_type.clone(),
            )
        });
        // 4ДФ: paid income (графа 3) and графи 4, 5 by the actual transfer to the budget
        let paid = paid_columns(ctx, org, p, &kinds, &mut df)?;
        let transferred = super::transferred::transferred_columns(ctx, org, p, &kinds)?;
        super::transferred::apply(ctx, &mut df, &transferred)?;
        let mut df: Vec<DfRow> = df.into_values().collect();
        for r in df.iter_mut() {
            load(&r.employee, &mut employees)?;
            let (_, _, tl) = &employees[&r.employee];
            if let Some(start) = tl.employment_start(p.last_day())
                && p.contains(start)
            {
                r.hired = Some(start);
            }
            if let Some(end) = tl.employment_end(p.first_day())
                && p.contains(end)
            {
                r.dismissed = Some(end);
            }
            if r.income_code.is_wages()
                && let Some(k) = psp_kind.get(&r.employee)
            {
                r.psp_code = psp_code(k).to_string();
            }
        }
        // 4ДФ is kept by natural person: one person's records (the main place of work and an
        // internal combined job) with the same income code and the same hire / dismissal dates form
        // one row (Порядок, наказ МФУ № 4 у ред. № 243, 4ДФ: a person has several rows only for
        // repeated hiring and dismissal in the period, графи 7, 8).
        let mut merged: Vec<DfRow> = Vec::new();
        for r in df {
            match merged.iter_mut().find(|m| {
                m.rnokpp == r.rnokpp
                    && m.income_code == r.income_code
                    && m.hired == r.hired
                    && m.dismissed == r.dismissed
            }) {
                Some(m) => {
                    m.accrued += r.accrued;
                    m.paid += r.paid;
                    m.pdfo_accrued += r.pdfo_accrued;
                    m.pdfo_paid += r.pdfo_paid;
                    m.ml_accrued += r.ml_accrued;
                    m.ml_paid += r.ml_paid;
                    if m.psp_code.is_empty() {
                        m.psp_code = r.psp_code;
                    }
                }
                None => merged.push(r),
            }
        }
        let mut df = merged;
        // Дія Сіті: the PDFO surcharge of a month that does not comply (пп. 170.14¹.5 ПКУ) goes
        // into the person's rows of the income it is charged on, by the preferential income of the
        // codes (`diia_decisions::SURCHARGE_IN_PAID_COLUMN`).
        let mut pref_by_person: BTreeMap<(String, IncomeFeature), Amount> = BTreeMap::new();
        for ((emp, code), a) in &df_pref {
            load(emp, &mut employees)?;
            *pref_by_person
                .entry((employees[emp].0.person_key(), *code))
                .or_insert(Amount::ZERO) += *a;
        }
        for (key, (pdfo_add, _, _)) in &surcharges {
            if !pdfo_add.is_positive() {
                continue;
            }
            let rows: Vec<usize> = (0..df.len())
                .filter(|i| {
                    employees[&df[*i].employee].0.person_key() == *key
                        && pref_by_person.contains_key(&(key.clone(), df[*i].income_code))
                })
                .collect();
            if rows.is_empty() {
                continue;
            }
            let parts = allocate(
                *pdfo_add,
                &rows
                    .iter()
                    .map(|i| pref_by_person[&(key.clone(), df[*i].income_code)])
                    .collect::<Vec<_>>(),
            );
            for (j, i) in rows.iter().enumerate() {
                df[*i].pdfo_accrued += parts[j];
                if crate::payroll::domain::diia_decisions::SURCHARGE_IN_PAID_COLUMN {
                    df[*i].pdfo_paid += parts[j];
                }
            }
        }
        // A row with nothing in any column (a first half storned in the month by maternity leave:
        // accrued and withheld, then reversed, never paid) is left out when the person has other
        // rows (Порядок № 4, 4ДФ: as many rows as the person has income codes).
        let empty = |r: &DfRow| {
            r.accrued.is_zero()
                && r.paid.is_zero()
                && r.pdfo_accrued.is_zero()
                && r.pdfo_paid.is_zero()
                && r.ml_accrued.is_zero()
                && r.ml_paid.is_zero()
        };
        let with_income: BTreeSet<String> = df
            .iter()
            .filter(|r| !empty(r))
            .map(|r| r.rnokpp.clone())
            .collect();
        df.retain(|r| !empty(r) || !with_income.contains(&r.rnokpp));
        // The income outside the payroll: the ФОП (ознака 157), the dividends (ознака 109).
        let other = other_income_rows(ctx, org, p)?;
        df.extend(other.rows);
        df.sort_by_key(|r| (r.rnokpp.clone(), r.income_code));
        let hc = crate::hr::headcount(ctx, org, p)?;
        let wage_persons: BTreeMap<String, bool> = df
            .iter()
            .filter(|r| r.income_code.is_wages() && r.accrued.is_positive())
            .map(|r| {
                (
                    r.rnokpp.clone(),
                    employees[&r.employee].1.female_for_reports(),
                )
            })
            .collect();
        let wage_women = wage_persons.values().filter(|f| **f).tally();
        let wage_count = wage_persons.iter().tally();
        let mut sex_unset: Vec<SexUnset> = d1
            .iter()
            .filter(|r| !employees[&r.employee].1.sex_known())
            .map(|r| SexUnset {
                name: format!("{} {} {}", r.last_name, r.first_name, r.middle_name)
                    .trim()
                    .to_string(),
                person: employees[&r.employee].0.person.id(),
            })
            .collect();
        sex_unset.sort_by_cached_key(|p| (engine::catalog::uk_sort_key(&p.name), p.person));
        sex_unset.dedup();
        Ok(TaxCalc {
            section1,
            d1,
            df,
            esv_rate: esv_rate_of(ctx, p.first_day(), false)?,
            average_staff: hc.average_rounded,
            average_staff_disabled: hc.disabled,
            wage_persons: wage_count,
            wage_women,
            wage_men: wage_count - wage_women,
            sex_unset,
            staff_on_last_day: hc.on_last_day,
            payroll_missing: !docs.iter().any(|d| d.doc_type == ACCRUAL_DOC),
            df_notices: other
                .notices
                .into_iter()
                .chain(paid.warnings)
                .chain(transferred.warnings)
                .collect(),
        })
    }
}

/// Д1 rows without sums for month `p`, for individuals in labour relations in the month who have no
/// Д1 row for it: a mobilized employee (ч. 3 ст. 119 КЗпП: the contract is not terminated, the
/// average earnings are not kept since 19.07.2022), a suspended contract (ст. 13 Закону № 2136-IX:
/// «не тягне за собою припинення трудових відносин»), a leave without pay for the whole month, or
/// the month's vacation pay accrued in an earlier month. Порядок № 4 (наказ Мінфіну від 13.01.2015
/// № 4, ред. № 39 і № 243), Д1, states the days in labour relations «лише в одному [рядку], а саме
/// у тому, у якому зазначаються дані про суми заробітної плати (за їх наявності)», so a row without
/// sums exists. ЗІР 201.06 № 44669: «працівники стосовно яких у Додатку Д1 … зазначено тільки
/// кількість днів перебування у трудових відносинах, проте ним не здійснювалося нарахування
/// заробітної плати у звітному періоді» (зокрема відпустка без збереження на весь період,
/// лікарняний, оплачений у наступному періоді, відпускні, нараховані в попередньому періоді). These
/// rows are not counted in рядок 092 (J0500110: 103), which comes from the wages of 4ДФ.
///
/// One row per natural person (the main record first): графа 08 is 1 (2 for a person with a
/// disability), no КТН, the month of action is `p`, графа 13 holds the days of leave without pay,
/// графа 14 the calendar days in labour relations. No row is formed for civil-law and gig
/// contractors (no labour relations), or for a month spent entirely on maternity or child care
/// leave: the maternity benefit rows of the leave's months carry its days (графа 15), and the
/// practice for child care leave without income is not to show the person (unverified).
fn days_only_rows(
    ctx: &ReadCtx<'_>,
    org: &Id,
    p: Period,
    d1: &[D1Row],
    absences: &Absences,
) -> Result<Vec<D1Row>> {
    let (from, to) = (p.first_day(), p.last_day());
    let mut employees = Employee::list(ctx, org)?;
    let by_person: BTreeMap<Id, String> =
        employees.iter().map(|e| (e.id, e.person_key())).collect();
    // Individuals who have a row for the month; one of those rows holds their days in labour
    // relations.
    let mut covered: BTreeSet<String> = d1
        .iter()
        .filter(|r| r.action == Some(p))
        .filter_map(|r| by_person.get(&r.employee).cloned())
        .collect();
    employees.retain(|e| !e.employment.is_contractor());
    // Each person's main record comes first: it gets the person's row.
    employees.sort_by_key(|e| (!e.is_main(), e.id));
    let mut out = Vec::new();
    for emp in employees {
        let key = emp.person_key();
        if covered.contains(&key) {
            continue;
        }
        let tl = Timeline::load(ctx, org, &emp)?;
        let employed: u32 = tl
            .clip(from, to)
            .iter()
            .map(|(a, b, _)| crate::hr::calendar_days(*a, *b))
            .sum();
        if employed == 0 {
            continue;
        }
        let maternity_or_care = absences.days_of(&emp.id, from, to, |k| {
            matches!(k, AbsenceKind::Maternity | AbsenceKind::ChildCare)
        });
        if maternity_or_care >= employed {
            continue;
        }
        covered.insert(key);
        let info = PersonInfo::of(ctx, &emp)?;
        let disabled = info.disabled_on(&emp, to);
        out.push(D1Row {
            employee: emp.id,
            rnokpp: info.rnokpp.clone(),
            last_name: info.last_name.clone(),
            first_name: info.first_name.clone(),
            middle_name: info.middle_name.clone(),
            citizen: info.citizen_ua,
            female: info.female_for_reports(),
            category: if disabled { "2" } else { "1" }.into(),
            accrual_type: String::new(),
            action: Some(p),
            sick_days: 0,
            unpaid_days: absences.days_of(&emp.id, from, to, AbsenceKind::is_unpaid_leave),
            employed_days: employed,
            maternity_days: 0,
            accrued: Amount::ZERO,
            within_max: Amount::ZERO,
            min_add: Amount::ZERO,
            esv: Amount::ZERO,
            main: emp.employment.is_main_place(),
            part_time: part_time(&emp, &tl, p),
            // The person's rate for the month (ч. 5, 13 ст. 8 Закону № 2464-VI); the row has no
            // sums.
            rate: esv_rate_of(ctx, from, disabled)?,
            disabled,
            esv_row: "1.1".into(),
            pref: Amount::ZERO,
            diia: false,
            days_only: true,
        });
    }
    Ok(out)
}

/// Д1 графа 22 «неповний робочий час» (a provisional decision): set by the card's mark or by a rate
/// below 1 on any day of the month. Порядок № 4 (ред. № 243), Д1, sets the mark when the person
/// works «неповний робочий день … неповний робочий тиждень …» by the agreement of the parties
/// (ст. 56 КЗпП). A contract for half of the rate is such an agreement, and the Порядок ties the
/// mark neither to the main place of work nor to the category (ГУ ПФУ в Чернівецькій області,
/// 23.02.2026), so an external combined job at 0,5 gets 1 too.
fn part_time(emp: &Employee, tl: &Timeline, month: Period) -> bool {
    emp.part_time
        || tl
            .clip(month.first_day(), month.last_day())
            .iter()
            .any(|(_, _, t)| t.rate < WorkRate::new(Decimal::ONE))
}

/// Effective ESV base of a month of action charged before a document (for documents written
/// before the `baseDelta` column existed).
fn prev_eff(
    ctx: &ReadCtx<'_>,
    org: &Id,
    emp: Ref<engine::kinds::Employee>,
    action: Period,
    doc: &Document,
) -> Result<Amount> {
    Ok(crate::payroll::registers::payroll_taxes::tax_facts(
        ctx,
        org,
        Some(&emp),
        crate::payroll::registers::payroll_accruals::history_bound(doc),
        Some(AnyDocRef(doc.id)),
    )?
    .iter()
    .filter(|t| t.tax == crate::payroll::registers::payroll_taxes::tax::ESV && t.action == action)
    .map(|t| t.base)
    .sum())
}

pub(super) fn allocate(total: Amount, weights: &[Amount]) -> Vec<Amount> {
    if weights.is_empty() {
        return Vec::new();
    }
    let first = || {
        let mut out = vec![Amount::ZERO; weights.len()];
        out[0] = total;
        out
    };
    if weights.iter().all(|w| w.is_zero()) {
        return first();
    }
    if weights.iter().any(|w| w.is_negative()) {
        // Rows of both signs in one month of action: a decrease for an earlier month next to that
        // month's sick or vacation pay accrued now. Each row keeps its own share (its base within
        // the maximum, its ESV at the line's rate): the total divided by the sum of the weights,
        // times the row's weight, with the rounding rest going to the largest row. A zero sum has
        // no ratio, so the total stays with the first row.
        let sum: Amount = weights.iter().copied().sum();
        if sum.is_zero() {
            return first();
        }
        let ratio = total.decimal() / sum.decimal();
        let mut out: Vec<Amount> = weights
            .iter()
            .map(|w| {
                Amount::new((w.decimal() * ratio).round_dp_with_strategy(
                    2,
                    rust_decimal::RoundingStrategy::MidpointAwayFromZero,
                ))
            })
            .collect();
        let rest = total - out.iter().copied().sum::<Amount>();
        // The weights are not empty (above): the largest row exists.
        if let Some(big) = (0..weights.len()).max_by_key(|i| weights[*i].decimal().abs()) {
            out[big] += rest;
        }
        return out;
    }
    crate::payroll::domain::rules::split_by_weights(total, weights)
}

/// The 4ДФ rows of an accrual: `(income code, amount)`. A kind with an annual tax-free limit
/// (нецільова матеріальна допомога, ПКУ пп. 170.7.3) gives the exempt part under code 169 and the
/// taxable excess under its own code. Any other kind gives the whole amount if its income is
/// reported in 4ДФ (taxable income and the maternity benefit, code 128).
pub fn df_parts(
    k: &crate::payroll::model::catalogs::accrual_kind::AccrualKind,
    r: &AccrualRow,
) -> Vec<(IncomeFeature, Amount)> {
    let mut out = Vec::new();
    if k.annual_exempt {
        if !r.exempt.is_zero() {
            out.push((
                crate::payroll::model::catalogs::accrual_kind::EXEMPT_AID_CODE,
                r.exempt,
            ));
        }
        let taxable = r.amount - r.exempt;
        if !taxable.is_zero() {
            out.push((k.income_feature, taxable));
        }
    } else if k.pdfo || k.military_levy || k.income_feature == IncomeFeature::MATERNITY {
        out.push((k.income_feature, r.amount));
    }
    out
}

/// The 4ДФ rows of a month outside the payroll, with their warnings and errors.
#[derive(Debug, Default)]
pub struct OtherIncome {
    pub rows: Vec<DfRow>,
    /// Notices of the catalogue: warnings, and errors of a row that cannot be filed (the kind
    /// of the code refuses the export).
    pub notices: Vec<engine::notice::Notice>,
}

/// Ознака доходу 157 — «Дохід, виплачений самозайнятій особі» (дод. 2 Порядку № 4).
pub const SELF_EMPLOYED_CODE: IncomeFeature = IncomeFeature::SELF_EMPLOYED;

/// Month `p`'s 4ДФ rows for income of individuals that the payroll does not accrue:
///
/// * **ознака 157**: the ФОП suppliers (`counterparty.kind = FOP`), from the ledger by the core's
///   settlement accounts ([`super::self_employed::self_employed_flows`]). Its графа 3а is accrued
///   in the month (the act, the receipt, with the VAT), графа 3 paid in the month (Порядок № 4
///   розд. II п. 4 пп. 2: «відображення у графі 3а є обов'язковим незалежно від того, виплачені
///   такі доходи чи ні», the norm settles it), графи 4а, 4, 5а, 5 are the ПДФО and the military
///   levy withheld from the ФОП, 0 if the ФОП gave a copy of the state registration document
///   (п. 177.8 ПКУ; without it, a warning: the tax agent withholds the taxes);
/// * **ознака 109**: the dividends of the participants who are individuals, from the port «Доходи
///   фізичних осіб» (`engine::ports::PersonIncome`, the finance module): графи 3а, 4а, 5а in the
///   month of the decision, графи 3, 4, 5 in the month of the payment (ПКУ пп. 170.5.4).
///
/// A row needs the individual's РНОКПП (графа 2). Without it the row is left out and the form gets
/// an error (the calculation is not filed with an invented code).
pub fn other_income_rows(ctx: &ReadCtx<'_>, org: &Id, p: Period) -> Result<OtherIncome> {
    let mut out = OtherIncome::default();
    for f in super::self_employed::self_employed_flows(ctx, org, p.first_day(), p.last_day())? {
        let Some(cp) = ctx.catalog_item_opt(&f.counterparty)? else {
            continue;
        };
        let rnokpp = cp.data.text_at(CounterpartyData::F.edrpou)?;
        if kernel::requisites::check_rnokpp(&rnokpp).is_err() {
            out.notices.push(engine::notice::Notice::new(
                PayrollFormNotice::DfRnokppMissing,
                format!(
                    "4ДФ, ознака доходу 157: у картці контрагента-ФОП «{}» не вказано правильний РНОКПП (поле «ЄДРПОУ / РНОКПП»), а за {} йому нараховано {} грн і виплачено {} грн. Заповніть РНОКПП і сформуйте розрахунок знову",
                    cp.name,
                    p.label_ua(),
                    kernel::format_amount_ua(f.accrued),
                    kernel::format_amount_ua(f.paid)
                ),
            ));
            continue;
        }
        if !engine::core_catalogs::fop_registration_confirmed(&cp.data, p.last_day())?
            && f.pdfo.is_zero()
        {
            out.notices.push(engine::notice::Notice::new(
                PayrollFormNotice::DfFopRegistrationUnconfirmed,
                format!(
                    "4ДФ, ознака доходу 157: у картці ФОП «{}» не зазначено підтвердження державної реєстрації (витяг з ЄДР). Податки не утримуються лише тоді, коли ФОП надав копію документа про державну реєстрацію (п. 177.8 ПКУ); без неї податковий агент утримує з доходу ПДФО і військовий збір. Внесіть номер і дату витягу в картку контрагента або утримайте податки",
                    cp.name
                ),
            ));
        }
        let mut r = DfRow::new(f.counterparty, &rnokpp, SELF_EMPLOYED_CODE);
        r.accrued = f.accrued;
        r.paid = f.paid;
        r.pdfo_accrued = f.pdfo;
        r.pdfo_paid = f.pdfo;
        r.ml_accrued = f.military_levy;
        r.ml_paid = f.military_levy;
        out.rows.push(r);
    }
    // Asks every module that pays income to natural persons (`Many`; if there are none, there are
    // no rows).
    for c in ctx.contributions::<dyn engine::ports::PersonIncome>() {
        for i in c.item().rows(ctx, org, p)? {
            if kernel::requisites::check_rnokpp(&i.rnokpp).is_err() {
                let name = ctx
                    .catalog_item_opt(&i.counterparty)?
                    .map(|c| c.name)
                    // saturate: the books have nothing for this key, so its cell in the form is 0
                    .unwrap_or_default();
                out.notices.push(engine::notice::Notice::new(
                    PayrollFormNotice::DfRnokppMissing,
                    format!(
                        "4ДФ, ознака доходу {}: у картці учасника «{name}» не вказано правильний РНОКПП. Заповніть його і сформуйте розрахунок знову",
                        i.income_code
                    ),
                ));
                continue;
            }
            // Every port provider takes its code from a constant of the directory (109 for
            // dividends, the `INCOME_CODE` of the sale of movable property), so a code outside it
            // is a defect of the provider, not of the accountant's data.
            let Some(feature) = IncomeFeature::parse(&i.income_code) else {
                return Err(Error::internal(format!(
                    "4ДФ: «{}» — не ознака доходу з довідника (три цифри)",
                    i.income_code
                )));
            };
            let mut r = DfRow::new(i.counterparty, &i.rnokpp, feature);
            r.accrued = i.accrued;
            r.paid = i.paid;
            r.pdfo_accrued = i.pdfo_accrued;
            r.pdfo_paid = i.pdfo_paid;
            r.ml_accrued = i.ml_accrued;
            r.ml_paid = i.ml_paid;
            out.rows.push(r);
        }
    }
    Ok(out)
}

/// Values of J0500111 for the report and tests: the computed data of the month.
pub fn tax_calc(ctx: &ReadCtx<'_>, org: &Id, p: Period) -> Result<TaxCalc> {
    TaxCalc::build(ctx, org, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn psp_codes_of_4df() {
        assert_eq!(psp_code("CHILDREN"), "04");
        assert_eq!(psp_code("BASIC"), "01");
        assert_eq!(psp_code("PP_200"), "03");
        assert_eq!(psp_code("STUDENT"), "02");
    }
}
