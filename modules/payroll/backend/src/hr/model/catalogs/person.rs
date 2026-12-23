//! HR data of the natural person (`person`, a core catalog): passport issue, addresses, education,
//! family, tenure before hiring, military registration, personal data notices.
//!
//! The module extends the core catalog: the fields and tables join the metadata of `person`
//! (generic form, versions, diffs). The checks of the extension reject the item; the age of the
//! e-ВОД is only a warning.

use std::collections::BTreeSet;

use chrono::NaiveDate;
use engine::extension::{Checks, Phase};
use engine::prelude::*;
use engine::typed::{CatalogFields, DocFields, DocTables, FieldEnum, FieldSet, Ref};
use kernel::Months;

use crate::hr::model::catalogs::tck::Tck;

/// The marital status of a person (`person.maritalStatus`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MaritalStatus {
    #[value(code = "SINGLE", label = "Не одружений (не заміжня)")]
    Single,
    #[value(code = "MARRIED", label = "Одружений (заміжня)")]
    Married,
    #[value(code = "DIVORCED", label = "Розлучений (розлучена)")]
    Divorced,
    #[value(code = "WIDOWED", label = "Вдівець (вдова)")]
    Widowed,
}

/// The values of [`MaritalStatus`].
pub const MARITAL: &[(&str, &str)] = MaritalStatus::OPTIONS;

/// Levels of education (Закон «Про освіту» ст. 10, 30–36; their match with the columns of П-2 is
/// unverified against the official form, № 495/656).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EducationLevel {
    #[value(code = "BASIC_SECONDARY", label = "Базова середня")]
    BasicSecondary,
    #[value(code = "COMPLETE_SECONDARY", label = "Повна загальна середня")]
    CompleteSecondary,
    #[value(code = "VOCATIONAL", label = "Професійна (професійно-технічна)")]
    Vocational,
    #[value(code = "PROFESSIONAL_PRE_HIGHER", label = "Фахова передвища")]
    ProfessionalPreHigher,
    #[value(code = "JUNIOR_BACHELOR", label = "Молодший бакалавр")]
    JuniorBachelor,
    #[value(code = "BACHELOR", label = "Бакалавр")]
    Bachelor,
    #[value(code = "MASTER", label = "Магістр")]
    Master,
    #[value(code = "PHD", label = "Доктор філософії")]
    Phd,
    #[value(code = "DOCTOR_SCIENCES", label = "Доктор наук")]
    DoctorSciences,
    #[value(code = "INCOMPLETE_HIGHER", label = "Неповна вища (до 2014 року)")]
    IncompleteHigher,
    #[value(code = "SPECIALIST", label = "Спеціаліст")]
    Specialist,
}

/// The values of [`EducationLevel`].
pub const EDUCATION_LEVELS: &[(&str, &str)] = EducationLevel::OPTIONS;

/// The document of a period of tenure before the hire.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TenureDocument {
    #[value(code = "LABOR_BOOK", label = "Трудова книжка")]
    LaborBook,
    #[value(code = "OK5", label = "Відомості з реєстру застрахованих осіб (ОК-5)")]
    Ok5,
    #[value(code = "OK7", label = "Відомості про стаж (ОК-7)")]
    Ok7,
    #[value(code = "CERTIFICATE", label = "Довідка")]
    Certificate,
    #[value(code = "OTHER", label = "Інший документ")]
    Other,
}

/// The values of [`TenureDocument`].
pub const TENURE_DOCUMENTS: &[(&str, &str)] = TenureDocument::OPTIONS;

/// Category of military registration (Порядок № 1487; додаток 5, графа 2).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MilitaryCategory {
    #[value(code = "CONSCRIPT", label = "Призовник")]
    Conscript,
    #[value(code = "LIABLE", label = "Військовозобов'язаний")]
    Liable,
    #[value(code = "RESERVIST", label = "Резервіст")]
    Reservist,
    #[value(code = "REMOVED", label = "Знятий з військового обліку")]
    Removed,
    #[value(code = "EXCLUDED", label = "Виключений з військового обліку")]
    Excluded,
    #[value(code = "NOT_LIABLE", label = "Не перебуває на військовому обліку")]
    NotLiable,
}

impl MilitaryCategory {
    /// Whether the person is on the military register: a conscript, a person liable for military
    /// service or a reservist (`queries::military::liable`).
    pub fn is_liable(self) -> bool {
        match self {
            MilitaryCategory::Conscript
            | MilitaryCategory::Liable
            | MilitaryCategory::Reservist => true,
            MilitaryCategory::Removed
            | MilitaryCategory::Excluded
            | MilitaryCategory::NotLiable => false,
        }
    }

    /// Removed or excluded from the registration: the row needs the reason.
    pub fn is_off_register(self) -> bool {
        match self {
            MilitaryCategory::Removed | MilitaryCategory::Excluded => true,
            MilitaryCategory::Conscript
            | MilitaryCategory::Liable
            | MilitaryCategory::Reservist
            | MilitaryCategory::NotLiable => false,
        }
    }
}

/// The values of [`MilitaryCategory`].
pub const MILITARY_CATEGORIES: &[(&str, &str)] = MilitaryCategory::OPTIONS;

/// The staff category of a person liable for military service.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StaffKind {
    #[value(code = "OFFICER", label = "Офіцерський склад")]
    Officer,
    #[value(code = "SERGEANT", label = "Сержантський і старшинський склад")]
    Sergeant,
    #[value(code = "SOLDIER", label = "Рядовий склад")]
    Soldier,
}

/// The values of [`StaffKind`].
pub const STAFF_KINDS: &[(&str, &str)] = StaffKind::OPTIONS;

/// The kind of the military registration document.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VodKind {
    #[value(code = "ELECTRONIC", label = "Електронний (Резерв+, Дія)")]
    Electronic,
    #[value(code = "PAPER", label = "Паперовий")]
    Paper,
}

/// The values of [`VodKind`].
pub const VOD_KINDS: &[(&str, &str)] = VodKind::OPTIONS;

/// The fitness for the service.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fitness {
    #[value(code = "FIT", label = "Придатний")]
    Fit,
    #[value(code = "LIMITED", label = "Обмежено придатний")]
    Limited,
    #[value(code = "UNFIT_REVIEW", label = "Тимчасово непридатний (з переоглядом)")]
    UnfitReview,
    #[value(code = "UNFIT_EXCLUDED", label = "Непридатний з виключенням з обліку")]
    UnfitExcluded,
}

/// The values of [`Fitness`].
pub const FITNESS: &[(&str, &str)] = Fitness::OPTIONS;

/// The kind of a personal data record.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PdKind {
    #[value(code = "NOTICE", label = "Повідомлення (ст. 12 Закону № 2297-VI)")]
    Notice,
    #[value(code = "CONSENT", label = "Згода (ст. 11 Закону № 2297-VI)")]
    Consent,
    #[value(code = "WITHDRAWAL", label = "Відкликання згоди")]
    Withdrawal,
}

/// What changed in a person's registration data (`person.dataChanges`): the changes under абз. 14
/// п. 34 Порядку № 1487 that the employer reports to the ТЦК «щомісяця до 5 числа», except the
/// place of work and the position (covered by the transfer orders, `hr.transfer`). Education and
/// marital status are not in абз. 14 п. 34.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DataChangeKind {
    #[value(code = "NAME", label = "Прізвище, власне ім'я, по батькові")]
    Name,
    #[value(code = "PASSPORT", label = "Паспорт")]
    Passport,
    #[value(
        code = "ADDRESS_REGISTERED",
        label = "Задеклароване (зареєстроване) місце проживання"
    )]
    AddressRegistered,
    #[value(code = "ADDRESS_ACTUAL", label = "Фактичне місце проживання")]
    AddressActual,
}

impl DataChangeKind {
    /// The change in the words of the notice: «змінено <what>».
    pub fn changed_text(self) -> &'static str {
        match self {
            DataChangeKind::Name => "змінено прізвище, власне ім'я, по батькові",
            DataChangeKind::Passport => "змінено паспорт",
            DataChangeKind::AddressRegistered => {
                "змінено задеклароване (зареєстроване) місце проживання"
            }
            DataChangeKind::AddressActual => "змінено фактичне місце проживання",
        }
    }
}

/// The values of [`PdKind`].
pub const PD_KINDS: &[(&str, &str)] = PdKind::OPTIONS;

const PERSONAL: &str = "Особисті дані";
const CONTACTS: &str = "Контакти";
const HR: &str = "Кадрові відомості";

/// The HR fields of a person card, in the core's groups «Особисті дані» and
/// «Контакти» and the personnel group «Кадрові відомості».
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct PersonHr {
    #[field(label = "Ким видано паспорт", facet = PERSONAL)]
    pub passport_issued_by: Option<String>,
    #[field(label = "Дата видачі паспорта", facet = PERSONAL)]
    pub passport_issue_date: Option<NaiveDate>,
    #[field(label = "Місце народження", facet = PERSONAL)]
    pub birth_place: Option<String>,
    #[field(label = "Сімейний стан", facet = PERSONAL)]
    pub marital_status: Option<MaritalStatus>,
    #[field(
        label = "Задеклароване (зареєстроване) місце проживання",
        ctor = text,
        facet = CONTACTS
    )]
    pub address_registered: Option<String>,
    #[field(label = "Фактичне місце проживання", ctor = text, facet = CONTACTS)]
    pub address_actual: Option<String>,
    #[field(label = "Знання іноземних мов", facet = HR)]
    pub languages: Option<String>,
    #[field(
        label = "Вести паперову трудову книжку",
        default_value(json!(false)),
        hint = "На вимогу працівника (ст. 48 КЗпП у ред. Закону № 1217-IX)",
        facet = HR
    )]
    pub labor_book_paper: bool,
    #[field(label = "Серія і номер трудової книжки", facet = HR)]
    pub labor_book_number: Option<String>,
    #[field(label = "Дата оцифрування трудової книжки", facet = HR)]
    pub labor_book_digitized: Option<NaiveDate>,
    #[field(
        label = "Внутрішньо переміщена особа",
        default_value(json!(false)),
        hint = "Довідка про взяття на облік ВПО; випробування при прийнятті не встановлюється (ст. 26 КЗпП)",
        facet = HR
    )]
    pub idp: bool,
}

/// A row of «Освіта» (`person.education`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct EducationRow {
    #[field(label = "Рівень освіти")]
    pub level: EducationLevel,
    #[field(label = "Заклад освіти")]
    pub institution: Option<String>,
    #[field(label = "Диплом (серія, номер)")]
    pub diploma: Option<String>,
    #[field(label = "Рік закінчення", plain)]
    pub year: Option<i64>,
    #[field(label = "Спеціальність")]
    pub specialty: Option<String>,
    #[field(label = "Кваліфікація")]
    pub qualification: Option<String>,
}

/// A row of «Склад сім'ї» (`person.family`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct FamilyRow {
    #[field(label = "Ступінь родинного зв'язку")]
    pub relation: String,
    #[field(label = "ПІБ")]
    pub name: String,
    #[field(label = "Рік народження", plain)]
    pub birth_year: Option<i64>,
}

/// A row of «Стаж до прийняття» (`person.tenure`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TenureRow {
    #[field(label = "З")]
    pub from: NaiveDate,
    #[field(label = "По")]
    pub to: NaiveDate,
    #[field(label = "Роботодавець")]
    pub employer: Option<String>,
    #[field(label = "Посада")]
    pub position: Option<String>,
    #[field(label = "Страховий стаж", default_value(json!(true)))]
    pub insurance: bool,
    #[field(label = "Загальний стаж", default_value(json!(true)))]
    pub general: bool,
    #[field(label = "Документ")]
    pub document: Option<TenureDocument>,
}

/// A row of «Військовий облік» (`person.military`): the registration data from a date.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct MilitaryRow {
    #[field(label = "Діє з")]
    pub from: NaiveDate,
    #[field(label = "Категорія обліку")]
    pub category: MilitaryCategory,
    #[field(label = "Склад")]
    pub staff_kind: Option<StaffKind>,
    #[field(label = "Військове звання")]
    pub rank: Option<String>,
    #[field(label = "Номер облікового запису в Реєстрі")]
    pub registry_number: Option<String>,
    #[field(label = "ВОС")]
    pub vos: Option<String>,
    #[field(label = "Військово-обліковий документ")]
    pub vod_kind: Option<VodKind>,
    #[field(label = "Номер ВОД")]
    pub vod_number: Option<String>,
    #[field(label = "Ким видано ВОД")]
    pub vod_issued_by: Option<String>,
    #[field(label = "Дата ВОД (формування е-ВОД)")]
    pub vod_date: Option<NaiveDate>,
    #[field(label = "ТЦК та СП")]
    pub tck: Option<Ref<Tck>>,
    #[field(label = "Підстава відстрочки")]
    pub deferral_basis: Option<String>,
    #[field(label = "Відстрочка до")]
    pub deferral_to: Option<NaiveDate>,
    #[field(label = "Спеціальний облік (бронювання)", default_value(json!(false)))]
    pub special_record: bool,
    #[field(label = "Відомості про службу", ctor = text)]
    pub service_info: Option<String>,
    #[field(label = "Дата наказу про мобілізацію")]
    pub mobilization_order_date: Option<NaiveDate>,
    #[field(label = "Придатність до служби")]
    pub fitness: Option<Fitness>,
    #[field(label = "Дата ВЛК")]
    pub vlk_date: Option<NaiveDate>,
    #[field(label = "Причина зняття (виключення) з обліку")]
    pub removal_reason: Option<String>,
}

/// A row of «Персональні дані» (`person.pdNotices`): a notice, a consent or its withdrawal.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PdNoticeRow {
    #[field(label = "Вид")]
    pub kind: PdKind,
    #[field(label = "Дата")]
    pub date: NaiveDate,
    #[field(label = "Мета обробки")]
    pub purpose: Option<String>,
    #[field(label = "Документ")]
    pub document: Option<String>,
}

/// A row of «Зміни облікових даних» (`person.dataChanges`): a dated change of the name, the
/// passport or an address (абз. 14 п. 34 Порядку № 1487); the card fields keep the new value.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DataChangeRow {
    #[field(label = "Діє з")]
    pub from: NaiveDate,
    #[field(label = "Вид")]
    pub kind: DataChangeKind,
    #[field(label = "Попереднє значення")]
    pub previous: Option<String>,
    #[field(
        label = "Документ-підстава",
        hint = "Найменування, номер і дата документа: пункт 8 повідомлення до ТЦК"
    )]
    pub basis: Option<String>,
}

/// The tables of the extension (stored as arrays in `person.data`).
pub const EDUCATION: &str = "education";
pub const FAMILY: &str = "family";
pub const TENURE: &str = "tenure";
pub const MILITARY: &str = "military";
pub const PD_NOTICES: &str = "pdNotices";
pub const DATA_CHANGES: &str = "dataChanges";

/// Tables of the extension, in the order of the card.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct PersonTables {
    #[table(label = "Освіта", rename = "education")]
    pub education: Vec<EducationRow>,
    #[table(label = "Склад сім'ї", rename = "family")]
    pub family: Vec<FamilyRow>,
    #[table(label = "Стаж до прийняття", rename = "tenure")]
    pub tenure: Vec<TenureRow>,
    #[table(label = "Військовий облік", rename = "military")]
    pub military: Vec<MilitaryRow>,
    #[table(label = "Персональні дані", rename = "pdNotices")]
    pub pd_notices: Vec<PdNoticeRow>,
    #[table(label = "Зміни облікових даних", rename = "dataChanges")]
    pub data_changes: Vec<DataChangeRow>,
}

fn rows<'a>(item: &'a CatalogItem, table: &str) -> Vec<&'a Row> {
    item.data
        .get(table)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .collect()
}

/// Rows of a table of a stored card (a blank value is `None`; a malformed one is the error of its
/// field).
fn drafts<R: FieldSet>(item: &CatalogItem, table: &str) -> Result<Vec<R::Draft>> {
    rows(item, table)
        .into_iter()
        .map(|r| R::read_draft(r).strict())
        .collect()
}

/// The rows of a table of the card being saved, for its own checks ([`check`]): a malformed value
/// is `None` here.
fn input_drafts<R: FieldSet>(item: &CatalogItem, table: &str) -> Vec<R::Draft> {
    rows(item, table)
        .into_iter()
        // saturate(input): `check` validates the card being saved; the generic check of the save
        // reports a malformed value in the row.
        .map(|r| R::read_draft(r).value)
        .collect()
}

/// The HR fields of a stored person card.
pub fn person_hr(item: &CatalogItem) -> Result<PersonHrDraft> {
    item.data_draft::<PersonHr>().strict()
}

/// The rows of «Персональні дані» of a person card.
pub fn pd_notices(item: &CatalogItem) -> Result<Vec<PdNoticeRowDraft>> {
    drafts::<PdNoticeRow>(item, PD_NOTICES)
}

/// The rows of «Зміни облікових даних» of a person card.
pub fn data_changes(item: &CatalogItem) -> Result<Vec<DataChangeRowDraft>> {
    drafts::<DataChangeRow>(item, DATA_CHANGES)
}

/// The gap of the late ВОД warning in words: «рік» for twelve months, otherwise a count such as «6
/// місяців».
fn gap_text(gap: Months) -> String {
    let n = gap.get();
    if n == Months::of_years(1).get() {
        return "рік".to_string();
    }
    let word = match (n % 10, n % 100) {
        (_, 11..=14) => "місяців",
        (1, _) => "місяць",
        (2..=4, _) => "місяці",
        _ => "місяців",
    };
    format!("{n} {word}")
}

/// Checks of the extension. Errors raised when the card is saved ([`Phase::Commit`]): unique dates
/// of the military rows, a reason for removal, a deferral after the start and ordered tenure
/// periods. A warning in every response ([`Phase::Edit`]): a ВОД dated more than `vod_gap` after
/// «Діє з» (the setting `hr.vod_date_gap_warning_months`, a year by default), because an e-ВОД is
/// formed on the day of the check.
pub(crate) fn check(item: &CatalogItem, vod_gap: Months, out: &mut Checks<PersonHr>) {
    let errors = out.phase() == Phase::Commit;
    let warnings = out.phase() == Phase::Edit;
    let (t, m) = (PersonTables::F, MilitaryRow::F);
    let mut seen: BTreeSet<NaiveDate> = BTreeSet::new();
    for (i, r) in input_drafts::<MilitaryRow>(item, MILITARY)
        .into_iter()
        .enumerate()
    {
        let label = format!("Військовий облік, рядок {}", i + 1);
        let from = r.from;
        if let Some(f) = from
            && !seen.insert(f)
            && errors
        {
            out.error_in(
                t.military,
                i,
                m.from,
                format!(
                    "{label}: дата «Діє з» {} повторюється — зміна облікових даних записується новим рядком з іншою датою",
                    kernel::format_date_ua(f)
                ),
            );
        }
        if errors
            && r.category.is_some_and(MilitaryCategory::is_off_register)
            && r.removal_reason
                .as_deref()
                // saturate: an optional value that was not entered means none (0 / empty), as the
                // form shows it
                .unwrap_or_default()
                .trim()
                .is_empty()
        {
            out.error_in(
                t.military,
                i,
                m.removal_reason,
                format!("{label}: для зняття (виключення) з обліку вкажіть причину"),
            );
        }
        if let (Some(f), Some(to)) = (from, r.deferral_to)
            && to < f
            && errors
        {
            out.error_in(
                t.military,
                i,
                m.deferral_to,
                format!("{label}: строк відстрочки раніше за дату «Діє з»"),
            );
        }
        if let (Some(f), Some(vod)) = (from, r.vod_date)
            && vod_gap.after(f).is_some_and(|last| vod > last)
            && warnings
        {
            out.notice(engine::notice::Notice::on(
                crate::hr::rules::notices::HrCardNotice::PersonVodDateLate,
                FieldError::new(
                    format!("data.{MILITARY}[{i}].{}", m.vod_date.name()),
                    format!(
                        "{label}: дата ВОД більш ніж на {} пізніша за «Діє з» — перевірте дату",
                        gap_text(vod_gap)
                    ),
                ),
            ));
        }
    }
    if !errors {
        return;
    }
    let mut changes: BTreeSet<(NaiveDate, &'static str)> = BTreeSet::new();
    for (i, r) in input_drafts::<DataChangeRow>(item, DATA_CHANGES)
        .into_iter()
        .enumerate()
    {
        let label = format!("Зміни облікових даних, рядок {}", i + 1);
        // A blank date or kind is reported as an error of the required field.
        if let (Some(f), Some(k)) = (r.from, r.kind)
            && !changes.insert((f, k.code()))
        {
            out.error_in(
                t.data_changes,
                i,
                DataChangeRow::F.kind,
                format!(
                    "{label}: зміна «{}» з {} уже записана",
                    k.label(),
                    kernel::format_date_ua(f)
                ),
            );
        }
    }
    for (i, r) in input_drafts::<TenureRow>(item, TENURE)
        .into_iter()
        .enumerate()
    {
        if let (Some(f), Some(to)) = (r.from, r.to)
            && to < f
        {
            out.error_in(
                t.tenure,
                i,
                TenureRow::F.to,
                format!(
                    "Стаж до прийняття, рядок {}: кінець періоду раніше за початок",
                    i + 1
                ),
            );
        }
    }
}

/// The military row in force on a date: the last row with `from ≤ date`.
pub fn military_on(person: &CatalogItem, date: NaiveDate) -> Result<Option<Row>> {
    let mut best: Option<(NaiveDate, &Row)> = None;
    for r in rows(person, MILITARY) {
        if let Some(f) = MilitaryRow::read_draft(r).strict()?.from
            && f <= date
            && best.is_none_or(|(b, _)| f >= b)
        {
            best = Some((f, r));
        }
    }
    Ok(best.map(|(_, r)| r.clone()))
}

/// [`military_on`] as a typed row (every field may be blank).
pub fn military_row_on(person: &CatalogItem, date: NaiveDate) -> Result<Option<MilitaryRowDraft>> {
    match military_on(person, date)? {
        Some(r) => Ok(Some(MilitaryRow::read_draft(&r).strict()?)),
        None => Ok(None),
    }
}
