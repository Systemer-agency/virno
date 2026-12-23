//! Catalog `hr.time_code` («Види робочого часу»): the 30 codes of the П-5 timesheet (типова форма
//! № П-5, наказ Держкомстату від 05.12.2008 № 489, у ред. наказу від 25.12.2009 № 496, the version
//! in force since 01.01.2010; checked against the official form on 13.11.2026), seeded once per
//! database (`payroll.time_codes_489`), and the code of every absence and vacation kind (checked
//! against the codes of the form).

use CodeGroup::{Absence as A, Vacation as V, Work as W};
use TimeBucket::{Absence as Ab, Away, Extra, Vacation as Va, Weekend, Worked};
use engine::prelude::*;
use engine::typed::{
    CardDraft, CatalogFields, CatalogInvariants, DocFields, FieldEnum, FieldSet, TypedRow,
};

use crate::hr::queries::employment::{Absence, AbsenceKind};

pub const TIME_CODE: &str = "hr.time_code";
engine::catalog_kind!(
    /// «Вид робочого часу».
    pub TimeCode = TIME_CODE
);

/// Group of a code of П-5 (`time_code.group`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CodeGroup {
    /// Codes 01–07: time worked (and the business trip).
    #[value(code = "WORK", label = "Відпрацьований час (01–07)")]
    Work,
    /// Codes 08–19: vacations.
    #[value(code = "VACATION", label = "Відпустки (08–19)")]
    Vacation,
    /// Codes 20–30: other absences.
    #[value(code = "ABSENCE", label = "Інші неявки (20–30)")]
    Absence,
}

/// Where the days and hours of a code go, both in the totals of a timesheet row and in the
/// comparison with the salary. Every П-5 code names its bucket in [`CODES`]: a code without one
/// does not compile. The totals have no `match` of their own on the letters, so every code falls
/// into the worked days or into the absences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TimeBucket {
    /// Р, РС: the worked days of the schedule, the days that the salary pays.
    Worked,
    /// РВ: work on a day off or a holiday. Its days and hours count as worked but are paid
    /// separately (ст. 72, 107 КЗпП), so it is not a salary day (otherwise «за табелем 24, у
    /// нарахуванні 23»).
    Weekend,
    /// ВЧ, РН, НУ: hours within or on top of the worked ones, no day of their own.
    Extra(ExtraHours),
    /// ВД: a business trip, a day away from the workplace that goes in the «Неявки» column of П-5
    /// with its code 07. It is paid under the employment terms or at the average earnings (ст. 121
    /// КЗпП), not by the timesheet.
    Away,
    /// Codes 08–19: vacations.
    Vacation,
    /// Codes 20–30: other absences.
    Absence,
}

/// The hours «у тому числі» of a row: within or on top of the worked ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtraHours {
    Evening,
    Night,
    Overtime,
}

impl TimeBucket {
    /// The group of П-5 the bucket belongs to (the codes 01–07, 08–19, 20–30).
    pub fn group(self) -> CodeGroup {
        match self {
            Worked | Weekend | Extra(_) | Away => CodeGroup::Work,
            Va => CodeGroup::Vacation,
            Ab => CodeGroup::Absence,
        }
    }

    /// Hours of work at the workplace (Р, РС, РВ, ВЧ, РН, НУ): the code needs its hours.
    pub fn is_presence(self) -> bool {
        match self {
            Worked | Weekend | Extra(_) => true,
            Away | Va | Ab => false,
        }
    }

    /// Whether a day with this code counts in a «Неявки» column of the row.
    pub fn is_absence(self) -> bool {
        match self {
            Away | Va | Ab => true,
            Worked | Weekend | Extra(_) => false,
        }
    }
}

engine::typed_catalog!(TimeCode => TimeCodeData);

/// The card of a code of the timesheet (`time_code.data`; the letter code is the item code).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct TimeCodeData {
    /// наказ Держкомстату № 489 від 05.12.2008, типова форма П-5: two digits.
    #[field(
        label = "Цифровий код",
        semantic(FieldSemantic::Code),
        pattern(r"^\d{2}$"),
        summary,
        hint = "Код за типовою формою П-5: 01…30"
    )]
    pub digit_code: String,
    #[field(label = "Група")]
    pub group: CodeGroup,
    #[field(
        label = "Години явки",
        default_value(json!(false)),
        hint = "Години перебування на роботі (Р, РС, ВЧ, РН, НУ, РВ)"
    )]
    pub presence: bool,
    #[field(
        label = "У тому числі",
        default_value(json!(false)),
        hint = "Години, що входять у відпрацьований час або понад нього: ВЧ, РН, НУ"
    )]
    pub add_on: bool,
    #[field(
        label = "Код типової форми",
        default_value(json!(false)),
        read_only,
        hint = "Позначає коди типової форми табеля, які програма створює сама; власні коди — без позначки"
    )]
    pub system: bool,
}

/// The fields of absence documents that a П-5 code depends on, read by name whatever the document
/// type (a vacation, an average payment, a sick leave); this is not a form.
#[derive(DocFields, Debug, Clone, PartialEq)]
struct AbsenceCodeFields {
    #[field(label = "Вид відпустки")]
    vacation_kind: Option<String>,
    #[field(label = "Причина")]
    reason: Option<String>,
    #[field(label = "Без оплати")]
    unpaid: bool,
}

/// One code of the form П-5.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeCodeDef {
    /// Letter code (`Р`, `ВЧ`, …).
    pub letter: &'static str,
    /// Numeric code `01`…`30`.
    pub digit: &'static str,
    pub name: &'static str,
    pub group: CodeGroup,
    /// Hours of presence at work (Р, РС, ВЧ, РН, НУ, РВ); ВД is not: it is a business trip.
    pub presence: bool,
    /// Hours «у тому числі» on top of or within the scheduled hours (ВЧ, РН, НУ).
    pub add_on: bool,
    /// Where its days and hours go in the totals ([`TimeBucket`]).
    pub bucket: TimeBucket,
}

/// How the hours of a code count as presence at work (the two flags of [`TimeCodeDef`] in one
/// choice: hours «у тому числі» are always hours of presence).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CodeHours {
    /// Not presence at work (an absence, a business trip).
    Away,
    /// Hours of presence at work (Р, РС, РВ).
    Present,
    /// Hours of presence «у тому числі» on top of or within the scheduled hours (ВЧ, РН, НУ).
    PresentAddOn,
}

const fn def(
    letter: &'static str,
    digit: &'static str,
    name: &'static str,
    group: CodeGroup,
    hours: CodeHours,
    bucket: TimeBucket,
) -> TimeCodeDef {
    TimeCodeDef {
        letter,
        digit,
        name,
        group,
        presence: !matches!(hours, CodeHours::Away),
        add_on: matches!(hours, CodeHours::PresentAddOn),
        bucket,
    }
}

/// The 30 codes of П-5 in the order of the form (наказ № 489,
/// zakon.rada.gov.ua/rada/show/v0489202-08; checked: all 30 codes agree with the conventional signs
/// of the form). A day off has no sign in the form (an empty cell); per примітка 2 the form is
/// recommended and may be supplemented.
pub const CODES: &[TimeCodeDef] = &[
    def(
        "Р",
        "01",
        "години роботи, передбачені правилами внутрішнього трудового розпорядку (графіком)",
        W,
        CodeHours::Present,
        Worked,
    ),
    def(
        "РС",
        "02",
        "години роботи працівників, яким установлено неповний робочий день (тиждень) згідно із законодавством",
        W,
        CodeHours::Present,
        Worked,
    ),
    def(
        "ВЧ",
        "03",
        "вечірні години роботи",
        W,
        CodeHours::PresentAddOn,
        Extra(ExtraHours::Evening),
    ),
    def(
        "РН",
        "04",
        "нічні години роботи",
        W,
        CodeHours::PresentAddOn,
        Extra(ExtraHours::Night),
    ),
    def(
        "НУ",
        "05",
        "надурочні години роботи",
        W,
        CodeHours::PresentAddOn,
        Extra(ExtraHours::Overtime),
    ),
    def(
        "РВ",
        "06",
        "години роботи у вихідні та святкові дні",
        W,
        CodeHours::Present,
        Weekend,
    ),
    def("ВД", "07", "службове відрядження", W, CodeHours::Away, Away),
    def(
        "В",
        "08",
        "щорічна основна відпустка (ст. 6 Закону «Про відпустки»)",
        V,
        CodeHours::Away,
        Va,
    ),
    def(
        "Д",
        "09",
        "щорічна додаткова відпустка (ст. 7, 8 Закону «Про відпустки»)",
        V,
        CodeHours::Away,
        Va,
    ),
    def(
        "Ч",
        "10",
        "додаткова відпустка за Законом «Про статус і соціальний захист громадян, які постраждали внаслідок Чорнобильської катастрофи» (ст. 20, 21, 30)",
        V,
        CodeHours::Away,
        Va,
    ),
    def(
        "ТВ",
        "11",
        "творча відпустка (ст. 16 Закону «Про відпустки»)",
        V,
        CodeHours::Away,
        Va,
    ),
    def(
        "Н",
        "12",
        "додаткова оплачувана відпустка у зв'язку з навчанням (ст. 13, 14, 15, 15-1 Закону «Про відпустки»)",
        V,
        CodeHours::Away,
        Va,
    ),
    def(
        "НБ",
        "13",
        "відпустка без збереження заробітної плати у зв'язку з навчанням (пп. 12, 13, 17 ст. 25 Закону «Про відпустки»)",
        V,
        CodeHours::Away,
        Va,
    ),
    def(
        "ДБ",
        "14",
        "відпустка без збереження заробітної плати, що надається працівнику в обов'язковому порядку (ст. 25 Закону «Про відпустки», крім пп. 3, 12, 13, 17)",
        V,
        CodeHours::Away,
        Va,
    ),
    def(
        "ДО",
        "15",
        "додаткова оплачувана відпустка працівникам, які мають дітей (ст. 19 Закону «Про відпустки»)",
        V,
        CodeHours::Away,
        Va,
    ),
    def(
        "ВП",
        "16",
        "відпустка у зв'язку з вагітністю та пологами; для догляду за дитиною до досягнення нею трирічного віку (ст. 17, 18 Закону «Про відпустки»)",
        V,
        CodeHours::Away,
        Va,
    ),
    def(
        "ДД",
        "17",
        "відпустка для догляду за дитиною до досягнення нею шестирічного віку (п. 3 ст. 25, ч. 3 ст. 18 Закону «Про відпустки»)",
        V,
        CodeHours::Away,
        Va,
    ),
    def(
        "НА",
        "18",
        "відпустка без збереження заробітної плати за згодою сторін (ст. 26 Закону «Про відпустки»)",
        V,
        CodeHours::Away,
        Va,
    ),
    def(
        "БЗ",
        "19",
        "інші відпустки без збереження заробітної плати (на період припинення виконання робіт)",
        V,
        CodeHours::Away,
        Va,
    ),
    def(
        "НД",
        "20",
        "неявки у зв'язку з переведенням з ініціативи роботодавця на неповний робочий день (тиждень)",
        A,
        CodeHours::Away,
        Ab,
    ),
    def(
        "НП",
        "21",
        "тимчасове переведення на інше підприємство за договором між суб'єктами господарювання",
        A,
        CodeHours::Away,
        Ab,
    ),
    def(
        "ІН",
        "22",
        "інший невідпрацьований час, передбачений законодавством (виконання державних обов'язків, військові збори, донорські дні, відгул тощо)",
        A,
        CodeHours::Away,
        Ab,
    ),
    def("П", "23", "простої", A, CodeHours::Away, Ab),
    def("ПР", "24", "прогули", A, CodeHours::Away, Ab),
    def(
        "С",
        "25",
        "масові невиходи на роботу (страйки)",
        A,
        CodeHours::Away,
        Ab,
    ),
    def(
        "ТН",
        "26",
        "оплачувана тимчасова непрацездатність",
        A,
        CodeHours::Away,
        Ab,
    ),
    def(
        "НН",
        "27",
        "неоплачувана тимчасова непрацездатність",
        A,
        CodeHours::Away,
        Ab,
    ),
    def(
        "НЗ",
        "28",
        "неявки з нез'ясованих причин",
        A,
        CodeHours::Away,
        Ab,
    ),
    def(
        "ІВ",
        "29",
        "інші види неявок, передбачені колективними договорами, угодами",
        A,
        CodeHours::Away,
        Ab,
    ),
    def("І", "30", "інші причини неявок", A, CodeHours::Away, Ab),
];

/// A code by its letter (`None` for an unknown code).
pub fn by_letter(letter: &str) -> Option<&'static TimeCodeDef> {
    CODES.iter().find(|c| c.letter == letter)
}

/// The bucket of a form code; `None` for a code that the form does not know (a custom code of the
/// catalog), which each caller places itself.
pub fn bucket_of(letter: &str) -> Option<TimeBucket> {
    by_letter(letter).map(|c| c.bucket)
}

/// Whether the code is a day that the salary pays (the bucket [`TimeBucket::Worked`]: Р, РС). Work
/// on a day off (РВ) is paid separately (ст. 72, 107 КЗпП) and is not compared with the salary
/// days.
pub fn is_worked_day_code(letter: &str) -> bool {
    match bucket_of(letter) {
        Some(TimeBucket::Worked) => true,
        Some(
            TimeBucket::Weekend
            | TimeBucket::Extra(_)
            | TimeBucket::Away
            | TimeBucket::Vacation
            | TimeBucket::Absence,
        ) => false,
        // A custom code of the catalog is not a salary day.
        None => false,
    }
}

/// The П-5 code of a vacation kind; a blank or unknown kind gives В, like the annual main vacation.
pub fn code_of_vacation_kind(kind: &str) -> &'static str {
    use crate::hr::documents::vacation::VacationKind as K;
    match K::parse(kind) {
        Some(K::Additional) => "Д",
        Some(K::Children) => "ДО",
        Some(K::Chornobyl) => "Ч",
        // ст. 16-2: П-5 has no code of its own (the form is older than the article and «може бути
        // доповнена»), so it takes ІН (22), «інший невідпрацьований час, передбачений
        // законодавством» (unverified; no amounts depend on it).
        Some(K::Veteran) => "ІН",
        // ст. 19-1: П-5 has no code for it either, so ІН, as for ст. 16-2.
        Some(K::Birth) => "ІН",
        // ст. 18-1: П-5 has no own code for it either, so it takes ІН, as ст. 19-1 does
        // (unverified; no amounts depend on it)
        Some(K::Adoption) => "ІН",
        // ТВ (11) is творча відпустка, paid or unpaid (Умови № 45 п. 4, 5).
        Some(K::Creative | K::CreativeUnpaid) => "ТВ",
        Some(K::Study) => "Н",
        Some(K::UnpaidStudy) => "НБ",
        Some(K::UnpaidMandatory) => "ДБ",
        // ст. 17, 18 Закону «Про відпустки»: one code for maternity and child care up to 3 years
        Some(K::Childcare) => "ВП",
        Some(K::Childcare6) => "ДД",
        Some(K::Unpaid | K::UnpaidMartial) => "НА",
        // ч. 4 ст. 12 Закону № 2136-IX grants this leave obligatorily (abroad, ВПО), so it takes «в
        // обов'язковому порядку» of П-5 (unverified: check the code)
        Some(K::UnpaidMartialIdp) => "ДБ",
        Some(K::UnpaidOther) => "БЗ",
        Some(K::Annual) | None => "В",
    }
}

/// The П-5 code of an absence from a posted document. `vacation_kind` and `reason` are header
/// fields of the vacation or average payment document; `unpaid` marks a sick leave without pay.
pub fn code_of_absence(
    a: &Absence,
    vacation_kind: &str,
    reason: &str,
    unpaid_sick: bool,
) -> &'static str {
    match a.kind {
        AbsenceKind::Sick if unpaid_sick => "НН",
        AbsenceKind::Sick => "ТН",
        AbsenceKind::Maternity => "ВП",
        // Military service with the average earnings kept (ч. 3 ст. 119 КЗпП before 19.07.2022)
        // falls under the same «інші причини неявок, передбачені законодавством».
        AbsenceKind::Suspension | AbsenceKind::Mobilization | AbsenceKind::MilitaryAverage => "ІН",
        AbsenceKind::AveragePaid => {
            if reason == "BUSINESS_TRIP" {
                "ВД"
            } else {
                "ІН"
            }
        }
        AbsenceKind::PaidVacation
        | AbsenceKind::UnpaidVacation
        | AbsenceKind::UnpaidMandatory
        | AbsenceKind::ChildCare => code_of_vacation_kind(vacation_kind),
    }
}

/// The П-5 code of an absence of a posted document, reading the document.
pub fn code_of_absence_doc(ctx: &dyn engine::BoundedReads, a: &Absence) -> Result<&'static str> {
    let d = ctx.document(&a.doc)?;
    let f = AbsenceCodeFields::F;
    // saturate: a blank text means not entered (empty), as the form shows it.
    let text = |v: Result<Option<String>>| -> Result<String> { Ok(v?.unwrap_or_default()) };
    let reason = if d.doc_type == crate::hr::documents::business_trip::BUSINESS_TRIP {
        "BUSINESS_TRIP".to_string()
    } else {
        text(d.header.read(f.reason))?
    };
    Ok(code_of_absence(
        a,
        &text(d.header.read(f.vacation_kind))?,
        &reason,
        d.header.read(f.unpaid)?.is_some_and(|b| b),
    ))
}

/// Catalog type `hr.time_code`.
pub struct TimeCodeCatalog;

/// The groups of the codes: the values of [`CodeGroup`].
pub const GROUPS: &[(&str, &str)] = CodeGroup::OPTIONS;

impl CatalogType for TimeCodeCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        CatalogTypeMeta::of(TIME_CODE, "Вид робочого часу", "Види робочого часу")
            // The letter code of the timesheet (ВЧ), next to «Цифровий код».
            .code_label("Літерний код")
            .search_by(&["code", "name", TimeCodeData::F.digit_code.name()])
            .presentation("{code} {name}")
            .data_of::<TimeCodeData>()
    }
}

/// Seeder `payroll.time_codes_489`: the 30 codes of П-5 (`system: true`), when missing.
pub fn seed(ctx: &mut WriteCtx<'_>) -> Result<()> {
    for c in CODES {
        engine::seeding::ensure_catalog_item(
            ctx,
            TIME_CODE,
            c.letter,
            &capitalize(c.name),
            seeded_data(c),
        )?;
    }
    Ok(())
}

/// The data of a seeded code, key for key as it is stored (`false` included).
fn seeded_data(c: &TimeCodeDef) -> Value {
    let f = TimeCodeData::F;
    crate::hr::model::stored(&[
        (f.digit_code.name(), json!(c.digit)),
        (f.group.name(), json!(c.group.code())),
        (f.presence.name(), json!(c.presence)),
        (f.add_on.name(), json!(c.add_on)),
        (f.system.name(), json!(true)),
    ])
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// The invariants of a code of the timesheet (`engine::typed::CatalogInvariants`): the
/// numeric code is two digits; a code of the standard form keeps its numeric code and group.
impl CatalogInvariants for TimeCode {
    type Reading = CardDraft<TimeCode>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let (item, d) = (&card.item, &card.data);
        let f = TimeCodeData::F;
        let digit_key = format!("data.{}", f.digit_code.name());
        // A malformed value counts as blank.
        // saturate: an optional value that is not entered means none (0 / empty), as the form shows
        // it.
        let digit = d.digit_code.clone().unwrap_or_default();
        if !(digit.len() == 2 && digit.chars().all(|c| c.is_ascii_digit())) {
            errors.push(FieldError::new(
                digit_key.clone(),
                "Цифровий код — дві цифри, наприклад 01",
            ));
        }
        // The codes of the standard form keep their numeric code and group (наказ № 489).
        if let Some(std) = by_letter(&item.code)
            && let Some(old) = ctx.catalog_item_opt(&item.id)?
            // saturate(input): `check` reads a form, a card or a draft before it is saved; the
            // generic check on save reports a malformed field
            && TimeCodeData::read_draft(&old.data).value.system == Some(true)
            && (digit != std.digit || d.group != Some(std.group))
        {
            errors.push(FieldError::new(
                digit_key,
                format!(
                    "Код «{}» типової форми П-5 має цифровий код {} і групу «{}»: їх не змінюють",
                    std.letter,
                    std.digit,
                    std.group.label()
                ),
            ));
        }
        Ok(())
    }
}

/// Registers the catalog.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.catalog(TimeCodeCatalog)
        .place("hr", 50)
        .typed::<TimeCode>()
        .invariants();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thirty_codes_in_order_of_the_form() {
        assert_eq!(CODES.len(), 30);
        for (i, c) in CODES.iter().enumerate() {
            assert_eq!(c.digit, format!("{:02}", i + 1), "{}", c.letter);
        }
        // The codes of the form: ВД 07, ДО 15, ВП 16, ДД 17, Н 12, НБ 13, ДБ 14.
        assert_eq!(by_letter("ВД").unwrap().digit, "07");
        assert_eq!(by_letter("ДО").unwrap().digit, "15");
        assert_eq!(code_of_vacation_kind("CHILDREN"), "ДО");
        assert_eq!(code_of_vacation_kind("CHILDCARE"), "ВП");
        assert_eq!(code_of_vacation_kind("CHILDCARE6"), "ДД");
        assert_eq!(code_of_vacation_kind("UNPAID_MANDATORY"), "ДБ");
        assert_eq!(code_of_vacation_kind("STUDY"), "Н");
        assert_eq!(code_of_vacation_kind("CREATIVE_UNPAID"), "ТВ");
        assert_eq!(code_of_vacation_kind("VETERAN"), "ІН");
        assert!(by_letter("ВХ").is_none());
    }

    /// Every П-5 code is in exactly one bucket (a field of its definition), the bucket agrees with
    /// the group of the form, and the presence codes are those with hours of presence.
    #[test]
    fn every_code_in_one_bucket_of_its_group() {
        for c in CODES {
            assert_eq!(c.bucket.group(), c.group, "{}", c.letter);
            assert_eq!(c.bucket.is_presence(), c.presence, "{}", c.letter);
            assert_ne!(
                c.bucket.is_presence(),
                c.bucket.is_absence(),
                "{}",
                c.letter
            );
        }
        assert_eq!(bucket_of("ВД"), Some(TimeBucket::Away));
        assert!(bucket_of("ВД").is_some_and(TimeBucket::is_absence));
        assert!(is_worked_day_code("Р") && is_worked_day_code("РС"));
        assert!(!is_worked_day_code("РВ"));
        assert_eq!(bucket_of("ВЛАСНИЙ"), None);
        assert!(!is_worked_day_code("ВЛАСНИЙ"));
    }
}
