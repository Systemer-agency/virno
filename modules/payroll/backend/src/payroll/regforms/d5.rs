//! Annex **Д5** of J0500111 (J0510511) — «Відомості про трудові відносини осіб та період
//! проходження військової служби» (наказ Мінфіну від 13.01.2015 № 4 у ред. наказу від 07.05.2026
//! № 243; Порядок заповнення, розділ II, підрозділ 2, пункт 5).
//!
//! The annex registers the insured persons in the register of the Pension Fund and is filed only
//! for a month in which at least one of these events happened (п. 5):
//!
//! * a labour contract was concluded or terminated (category 1 — main place of work, 2 — combined
//!   job), a civil-law contract was concluded or terminated (category 3), a gig contract of a Дія
//!   Сіті resident was concluded or terminated (category 9 — «особи, які є гіг-спеціалістами за
//!   гіг-контрактом», п. 5, графа 07);
//! * the person was transferred to another permanent position or job, appointed to a new position
//!   or moved to another division (графа 12 = 1);
//! * a maternity leave (category 5), a leave to care for a child under three (category 6) or from
//!   three to six years (category 4) began or ended.
//!
//! Columns (п. 5 of the Порядок; tags of XSD J0510511):
//!
//! | Графа | Tag | Content |
//! |---|---|---|
//! | 05 | `T1RXXXXG5` | citizen of Ukraine (1 / 0) |
//! | 06 | `T1RXXXXG6` | category 3 only: 1 — the person also works under a labour contract |
//! | 07 | `T1RXXXXG7` | category of the person (1–9) |
//! | 08 | `T1RXXXXG8S` | РНОКПП |
//! | 09 | `T1RXXXXG91S`…`G93S` | surname, name, patronymic |
//! | 10 | `T1RXXXXG101D`, `G102D` | start and end dates — only the dates in the reported month |
//! | 11 | `T1RXXXXG11` | category 2 only: 1 — the person is the main employee and a combined worker at the same time (internal combined job) |
//! | 12 | `T1RXXXXG12` | 1 — transfer, appointment to another position, move to another division |
//! | 13, 14 | `T1RXXXXG13S`, `G14S` | professional title of the work (the profession of the position, `position.profession`; the position name when none is chosen) and its code by ДК 003:2010 (the XSD gives графа 14 the type of a code) |
//! | 15 | `T1RXXXXG15S` | position as recorded in the employment record book: the name of the position of the order |
//! | 16 | `T1RXXXXG16S` | the document: order, contract |
//! | 17 | `T1RXXXXG17S` | the ground of termination in the exact wording of the law with the article and paragraph |
//! | 18 | `T1RXXXXG18D` | date the new workplace was created (field of the hire order) |
//! | 20 | `T1RXXXXG20` | «Ознака (0,1)» — only in a «Звітний новий» / «Уточнюючий»: 0 — the row is entered, 1 — excluded (footnote 10 of the form; [`corrections`]); графа 19 of ФІЗ-Д5 |
//!
//! Графа 19 «Військове звання» (`T1RXXXXG19S`) is not for ordinary employers (military service) and
//! is left empty, as the XSD allows.
//!
//! A person dismissed and hired again in the same month gets two rows: first with the end date,
//! then with the start date (п. 5). A hire and a dismissal of the same contract within the month
//! are one row with both dates.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::TypedRow;
use kernel::OnDate;
use serde::Serialize;

use engine::notice::Notice;

use crate::hr::HrCardNotice;
use crate::hr::PersonInfo;
use crate::hr::{DismissalBasis, HR_REGISTER, TermsEvent};
use crate::hr::{
    DismissalHeader, HrTermsRecord, PositionProfession, ProfessionData, VacationHeader,
    classifier_code,
};
use crate::hr::{Employee, EmploymentType};
use crate::hr::{Timeline, doc_types};
use crate::payroll::documents::maternity_leave::MaternityLeaveHeader;
use crate::payroll::model::catalogs::gph_contract::{
    GPH_CONTRACT, GigTermination, GphContractData,
};
use crate::payroll::model::norms::NEW_WORKPLACE_MARK_MONTHS;
use crate::payroll::rules::notices::PayrollFormNotice;

/// Vacation kinds that make a Д5 row and their category (графа 07).
// not-a-norm: form: the person category codes of графа 07 in table Д5 (Порядок № 4) belong to the
// structure of the form and are versioned with it.
const LEAVE_CATEGORIES: &[(&str, u8)] = &[("CHILDCARE6", 4), ("CHILDCARE", 6)];

/// Category of a gig specialist under a gig contract (графа 07, Порядок № 4 у ред. № 243).
const GIG_CATEGORY: u8 = 9;
/// Category of a maternity leave (графа 07).
const MATERNITY_CATEGORY: u8 = 5;

/// A row of annex Д5.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct D5Row {
    pub employee: Id,
    pub name: String,
    pub citizen: bool,
    pub rnokpp: String,
    pub last_name: String,
    pub first_name: String,
    pub middle_name: String,
    /// Графа 07: 1 — main place of work, 2 — combined job, 3 — civil-law contract, 4 — leave
    /// to care for a child from three to six, 5 — maternity leave, 6 — leave to care for a
    /// child under three.
    pub category: u8,
    /// Графа 06 (category 3 only).
    pub also_employee: Option<bool>,
    /// Графа 11 (category 2 only).
    pub internal_combo: Option<bool>,
    /// Графа 12.
    pub transfer: bool,
    pub start: Option<NaiveDate>,
    pub end: Option<NaiveDate>,
    /// Графа 13: professional title of the work by ДК 003:2010 (the profession of the position).
    pub profession: String,
    /// Графа 14: code by the classifier of professions ДК 003:2010.
    pub profession_code: String,
    /// Графа 15: the position as in the order and the employment record book.
    pub position: String,
    /// Графа 16: the document.
    pub document: String,
    /// Графа 17: the ground of termination.
    pub termination: String,
    /// Графа 18: the date the new workplace was created.
    pub new_workplace: Option<NaiveDate>,
    /// Графа 20 «Ознака (0,1)» of a «Звітний новий» or «Уточнюючий» package ([`corrections`]);
    /// `None` in a «Звітний» one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<RowMark>,
}

/// Графа 20 «Ознака (0,1)» of Д5. Footnote 10 of the form (наказ № 243): «Відображається ознака
/// "0", якщо рядок потрібно ввести, чи ознака "1", якщо рядок потрібно виключити. Графа 20
/// заповнюється для «Звітного нового» та «Уточнюючого» Розрахунків ЮО»; Порядок № 4, розд. II,
/// підрозд. 3, п. 7, абз. 3–5.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RowMark {
    /// «0» — a new or a missed row is entered.
    Enter,
    /// «1» — a row filed earlier by mistake is excluded (all its graphs repeated).
    Exclude,
}

impl RowMark {
    /// The value of графа 20.
    pub fn code(self) -> u32 {
        match self {
            RowMark::Enter => 0,
            RowMark::Exclude => 1,
        }
    }
}

/// The tag of графа 20 «Ознака (0,1)» of Д5 (J0510511, J0510510).
pub const MARK_D5: &str = "T1RXXXXG20";
/// The tag of графа 19 «Ознака (0,1)» of ФІЗ-Д5 (F0510511). The individual's form has no графа 19
/// «Військове звання», and its footnote 9 is the same as footnote 10 of Д5.
pub const MARK_FIZ_D5: &str = "T1RXXXXG19";

/// The values of graphs 05–18 of a row as they are written to the file (the texts go through the
/// windows-1251 substitutions and are trimmed). They make two rows the same row of the register.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RowKey {
    citizen: bool,
    also_employee: Option<bool>,
    category: u8,
    texts: [String; 9],
    start: Option<NaiveDate>,
    end: Option<NaiveDate>,
    internal_combo: Option<bool>,
    transfer: bool,
    new_workplace: Option<NaiveDate>,
}

fn written(s: &str) -> String {
    let s = s.trim();
    regforms::cp1251::prepare(s)
        .unwrap_or_else(|_| s.to_string())
        .trim()
        .to_string()
}

impl D5Row {
    fn key(&self) -> RowKey {
        RowKey {
            citizen: self.citizen,
            also_employee: self.also_employee,
            category: self.category,
            texts: [
                written(&self.rnokpp),
                written(&self.last_name),
                written(&self.first_name),
                written(&self.middle_name),
                written(&self.profession),
                written(&self.profession_code),
                written(&self.position),
                written(&self.document),
                written(&self.termination),
            ],
            start: self.start,
            end: self.end,
            internal_combo: self.internal_combo,
            transfer: self.transfer,
            new_workplace: self.new_workplace,
        }
    }

    /// The date of the row's event, by which the rows of one person are sorted.
    fn event_date(&self) -> Option<NaiveDate> {
        match (self.start, self.end) {
            (Some(s), Some(e)) => Some(s.min(e)),
            (s, e) => s.or(e),
        }
    }
}

/// Annex Д5 of a month with the problems found in the source data.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct D5 {
    pub rows: Vec<D5Row>,
    /// What to fix in the source data before the filing (notices of the catalogue).
    #[serde(skip)]
    pub warnings: Vec<Notice>,
}

/// The wording of the ground for terminating a gig contract, with its paragraph (ч. 3 ст. 18 Закону
/// № 1667-IX). п. 5 of the Порядок № 4 wants графа 17 «у точній відповідності з формулюванням
/// закону із посиланням на відповідну статтю, пункт закону». An unknown or empty code gets the
/// default, the expiry of the term of the contract (п. 2).
pub fn gig_termination_text(ground: Option<GigTermination>) -> &'static str {
    match ground {
        Some(GigTermination::Agreement) => {
            "угода сторін, пункт 1 частини третьої статті 18 Закону України «Про стимулювання розвитку цифрової економіки в Україні»"
        }
        Some(GigTermination::ByResident) => {
            "одностороння відмова резидента Дія Сіті від гіг-контракту, пункт 3 частини третьої статті 18 Закону України «Про стимулювання розвитку цифрової економіки в Україні»"
        }
        Some(GigTermination::BySpecialist) => {
            "одностороння відмова гіг-спеціаліста від гіг-контракту, пункт 4 частини третьої статті 18 Закону України «Про стимулювання розвитку цифрової економіки в Україні»"
        }
        Some(GigTermination::StatusLost) => {
            "втрата статусу резидента Дія Сіті, пункт 5 частини третьої статті 18 Закону України «Про стимулювання розвитку цифрової економіки в Україні»"
        }
        Some(GigTermination::ByContract) => {
            "підстави, передбачені гіг-контрактом, пункт 6 частини третьої статті 18 Закону України «Про стимулювання розвитку цифрової економіки в Україні»"
        }
        Some(GigTermination::TermExpired) | None => {
            "закінчення строку дії гіг-контракту, пункт 2 частини третьої статті 18 Закону України «Про стимулювання розвитку цифрової економіки в Україні»"
        }
    }
}

/// The exact wording of a dismissal ground with the article (п. 5 of the Порядок: «у точній
/// відповідності з формулюванням закону із посиланням на відповідну статтю, пункт закону»).
pub fn termination_text(basis: DismissalBasis) -> Option<&'static str> {
    Some(match basis {
        DismissalBasis::Art36P1 => {
            "угода сторін, пункт 1 частини першої статті 36 Кодексу законів про працю України"
        }
        DismissalBasis::Art36P2 => {
            "закінчення строку трудового договору, пункт 2 частини першої статті 36 Кодексу законів про працю України"
        }
        DismissalBasis::Art36P3 => {
            "призов або вступ працівника на військову службу, направлення на альтернативну (невійськову) службу, пункт 3 частини першої статті 36 Кодексу законів про працю України"
        }
        DismissalBasis::Art36P5 => {
            "переведення працівника, за його згодою, на інше підприємство, в установу, організацію, пункт 5 частини першої статті 36 Кодексу законів про працю України"
        }
        DismissalBasis::Art36P6 => {
            "відмова працівника від продовження роботи у зв'язку із зміною істотних умов праці, пункт 6 частини першої статті 36 Кодексу законів про працю України"
        }
        // Each point of the law has its own value: the new points of ст. 36 and 40, the points of
        // ст. 41, and ст. 45.
        DismissalBasis::Art36P7 => {
            "набрання законної сили вироком суду, яким працівника засуджено до позбавлення волі або до іншого покарання, яке виключає можливість продовження даної роботи, пункт 7 частини першої статті 36 Кодексу законів про працю України"
        }
        DismissalBasis::Art36P8 => {
            "підстави, передбачені трудовим договором з нефіксованим робочим часом, контрактом, пункт 8 частини першої статті 36 Кодексу законів про працю України"
        }
        DismissalBasis::Art36P8_2 => {
            "смерть працівника, визнання його судом безвісно відсутнім або оголошення померлим, пункт 8-2 частини першої статті 36 Кодексу законів про працю України"
        }
        DismissalBasis::Art36P8_3 => {
            "відсутність працівника на роботі та інформації про причини такої відсутності понад чотири місяці поспіль, пункт 8-3 частини першої статті 36 Кодексу законів про працю України"
        }
        DismissalBasis::Art38 => {
            "за власним бажанням, частина перша статті 38 Кодексу законів про працю України"
        }
        DismissalBasis::Art38Violation => {
            "за власним бажанням у зв'язку з невиконанням роботодавцем законодавства про працю, умов колективного чи трудового договору, частина третя статті 38 Кодексу законів про працю України"
        }
        DismissalBasis::Art39Violation => {
            "розірвання строкового трудового договору з ініціативи працівника у зв'язку з порушенням роботодавцем законодавства про працю, умов колективного чи трудового договору, стаття 39 Кодексу законів про працю України"
        }
        DismissalBasis::Art40P1 => {
            "зміни в організації виробництва і праці, скорочення чисельності або штату працівників, пункт 1 частини першої статті 40 Кодексу законів про працю України"
        }
        DismissalBasis::Art40P1Liquidation => {
            "ліквідація підприємства, установи, організації, пункт 1 частини першої статті 40 Кодексу законів про працю України"
        }
        DismissalBasis::Art40P2 => {
            "виявлена невідповідність працівника займаній посаді або виконуваній роботі, пункт 2 частини першої статті 40 Кодексу законів про працю України"
        }
        DismissalBasis::Art40P3 => {
            "систематичне невиконання працівником без поважних причин обов'язків, покладених на нього трудовим договором або правилами внутрішнього трудового розпорядку, якщо до працівника раніше застосовувалися заходи дисциплінарного стягнення, пункт 3 частини першої статті 40 Кодексу законів про працю України"
        }
        DismissalBasis::Art40P4 => {
            "прогул (в тому числі відсутність на роботі більше трьох годин протягом робочого дня) без поважних причин, пункт 4 частини першої статті 40 Кодексу законів про працю України"
        }
        DismissalBasis::Art40P5 => {
            "нез'явлення на роботу протягом більш як чотирьох місяців підряд внаслідок тимчасової непрацездатності, пункт 5 частини першої статті 40 Кодексу законів про працю України"
        }
        DismissalBasis::Art40P6 => {
            "поновлення на роботі працівника, який раніше виконував цю роботу, пункт 6 частини першої статті 40 Кодексу законів про працю України"
        }
        DismissalBasis::Art40P7 => {
            "появи на роботі в нетверезому стані, у стані наркотичного або токсичного сп'яніння, пункт 7 частини першої статті 40 Кодексу законів про працю України"
        }
        DismissalBasis::Art40P8 => {
            "вчинення за місцем роботи викрадення (в тому числі дрібного) майна роботодавця, пункт 8 частини першої статті 40 Кодексу законів про працю України"
        }
        DismissalBasis::Art40P11 => {
            "встановлення невідповідності працівника займаній посаді, на яку його прийнято, або виконуваній роботі протягом строку випробування, пункт 11 частини першої статті 40 Кодексу законів про працю України"
        }
        DismissalBasis::Art40P12 => {
            "вчинення працівником мобінгу (цькування), встановленого судовим рішенням, що набрало законної сили, пункт 12 частини першої статті 40 Кодексу законів про працю України"
        }
        DismissalBasis::Art41P1 => {
            "одноразове грубе порушення трудових обов'язків, пункт 1 частини першої статті 41 Кодексу законів про працю України"
        }
        DismissalBasis::Art41P1_1 => {
            "винні дії керівника підприємства, установи, організації, внаслідок чого заробітна плата виплачувалася несвоєчасно або в розмірах, нижчих від установленого законом розміру мінімальної заробітної плати, пункт 1-1 частини першої статті 41 Кодексу законів про працю України"
        }
        DismissalBasis::Art41P1_2 => {
            "вчинення керівником підприємства, установи, організації мобінгу (цькування) та/або невжиття заходів щодо його припинення, встановленого судовим рішенням, що набрало законної сили, пункт 1-2 частини першої статті 41 Кодексу законів про працю України"
        }
        DismissalBasis::Art41P2 => {
            "винні дії працівника, який безпосередньо обслуговує грошові, товарні або культурні цінності, якщо ці дії дають підстави для втрати довір'я до нього з боку роботодавця, пункт 2 частини першої статті 41 Кодексу законів про працю України"
        }
        DismissalBasis::Art41P3 => {
            "вчинення працівником, який виконує виховні функції, аморального проступку, не сумісного з продовженням даної роботи, пункт 3 частини першої статті 41 Кодексу законів про працю України"
        }
        DismissalBasis::Art41P4 => {
            "перебування всупереч вимогам Закону України «Про запобігання корупції» у прямому підпорядкуванні у близької особи, пункт 4 частини першої статті 41 Кодексу законів про працю України"
        }
        DismissalBasis::Art41P4_1 => {
            "наявність у працівника реального чи потенційного конфлікту інтересів, який має постійний характер і не може бути врегульований в інший спосіб, передбачений Законом України «Про запобігання корупції», пункт 4-1 частини першої статті 41 Кодексу законів про працю України"
        }
        DismissalBasis::Art41P5 => {
            "припинення повноважень посадових осіб, пункт 5 частини першої статті 41 Кодексу законів про працю України"
        }
        DismissalBasis::Art41P6 => {
            "неможливість забезпечення працівника роботою, визначеною трудовим договором, у зв'язку із знищенням (відсутністю) виробничих, організаційних та технічних умов, засобів виробництва або майна роботодавця внаслідок бойових дій, пункт 6 частини першої статті 41 Кодексу законів про працю України"
        }
        DismissalBasis::Art45 => {
            "розірвання трудового договору з керівником на вимогу виборного органу первинної профспілкової організації (профспілкового представника), стаття 45 Кодексу законів про працю України"
        }
        // ч. 1 ст. 4 Закону № 2136-IX (zakon.rada.gov.ua/laws/show/2136-20, стан на 11.12.2026): «У
        // зв'язку з веденням бойових дій у районах, в яких розташоване підприємство, установа,
        // організація, та існування загрози для життя і здоров'я працівника він може розірвати
        // трудовий договір за власною ініціативою у строк, зазначений у його заяві …». The wording
        // below puts the law's word «існування» in the instrumental case. The ground is not ст. 7,
        // which is about personnel records.
        DismissalBasis::Law2136Art4 => {
            "розірвання трудового договору з ініціативи працівника у зв'язку з веденням бойових дій у районах, в яких розташоване підприємство, установа, організація, та існуванням загрози для життя і здоров'я працівника, частина перша статті 4 Закону України «Про організацію трудових відносин в умовах воєнного стану»"
        }
        DismissalBasis::Other => return None,
    })
}

/// Whether `code` is a code of the classifier of professions ДК 003:2010 as the XSD J0510511
/// accepts it (type `DGKOD_KP`): `XXXX` or `XXXX.X`, where the digit after the point is not 0, and
/// a code starting with 0 continues with 1, 2 or 3.
pub fn profession_code_valid(code: &str) -> bool {
    let (head, tail) = match code.split_once('.') {
        Some((h, t)) => (h, Some(t)),
        None => (code, None),
    };
    let b = head.as_bytes();
    let head_ok = b.len() == 4
        && b.iter().all(u8::is_ascii_digit)
        && (b[0] != b'0' || matches!(b[1], b'1'..=b'3'));
    let tail_ok = match tail {
        None => true,
        Some(t) => t.len() == 1 && matches!(t.as_bytes()[0], b'1'..=b'9'),
    };
    head_ok && tail_ok
}

fn order_text(number: &str, date: NaiveDate) -> String {
    format!("Наказ № {number} від {}", kernel::format_date_ua(date))
}

fn join_docs(a: &str, b: &str) -> String {
    match (a.is_empty(), b.is_empty()) {
        (true, _) => b.to_string(),
        (_, true) => a.to_string(),
        _ if a == b => a.to_string(),
        _ => format!("{a}; {}", lower_first(b)),
    }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().chain(c).collect(),
        None => String::new(),
    }
}

/// Position columns 13–15 of a labour row.
struct PositionCols {
    profession: String,
    code: String,
    position: String,
}

/// An HR event of the month taken from the register `payroll.hr` (or from the card).
struct HrEvent {
    date: NaiveDate,
    kind: HrKind,
    doc: Option<Document>,
    position: Option<Id>,
    division: Option<Id>,
}

#[derive(PartialEq, Clone, Copy)]
enum HrKind {
    Hire,
    Transfer,
    /// The last working day.
    Dismissal,
}

struct Builder<'a, 'c> {
    ctx: &'a ReadCtx<'c>,
    p: Period,
    rows: Vec<D5Row>,
    warnings: Vec<Notice>,
    positions: BTreeMap<Id, CatalogItem>,
}

impl Builder<'_, '_> {
    fn base_row(&self, emp: &Employee, info: &PersonInfo, category: u8) -> D5Row {
        D5Row {
            employee: emp.id,
            name: emp.name.clone(),
            citizen: info.citizen_ua,
            rnokpp: info.rnokpp.clone(),
            last_name: info.last_name.clone(),
            first_name: info.first_name.clone(),
            middle_name: info.middle_name.clone(),
            category,
            also_employee: None,
            internal_combo: None,
            transfer: false,
            start: None,
            end: None,
            profession: String::new(),
            profession_code: String::new(),
            position: String::new(),
            document: String::new(),
            termination: String::new(),
            new_workplace: None,
            mark: None,
        }
    }

    fn in_month(&self, d: Option<NaiveDate>) -> Option<NaiveDate> {
        d.filter(|d| self.p.contains(*d))
    }

    fn position_cols(&mut self, emp: &Employee, position: Option<Id>) -> Result<PositionCols> {
        let Some(id) = position else {
            self.warnings.push(Notice::new(
                PayrollFormNotice::D5PositionMissing,
                format!(
                    "Д5: для «{}» не вказано посаду — графи 13–15 не заповнено",
                    emp.name
                ),
            ));
            return Ok(PositionCols {
                profession: String::new(),
                code: String::new(),
                position: String::new(),
            });
        };
        if !self.positions.contains_key(&id) {
            let item = self.ctx.catalog_item(&id)?;
            self.positions.insert(id, item);
        }
        let item = self.positions[&id].clone();
        // By Порядок № 4, розд. II, підрозд. 2, п. 5, графи 13, 14 take «код класифікатора
        // професій, професійна назва роботи вибираються із довідника, що відповідає … ДК 003:2010»,
        // and графа 15 takes «назва посади відповідає запису у трудовій книжці». So the position of
        // the order («Senior Developer») and the professional title of its profession
        // («Інженер-програміст») may differ. Without a profession, the position name serves as the
        // professional title.
        let profession = match item.data.read(PositionProfession::F.profession)? {
            Some(pid) => self.ctx.catalog_item_opt(&pid.id())?,
            None => None,
        };
        let mut code = classifier_code(&item.data)?.trim().to_string();
        if code.is_empty()
            && let Some(p) = &profession
        {
            code = p
                .data
                .text_at(ProfessionData::F.kp_code)?
                .trim()
                .to_string();
        }
        if code.is_empty() {
            self.warnings.push(Notice::new(
                PayrollFormNotice::D5ProfessionCodeMissing,
                format!(
                    "Д5: у посади «{}» немає коду за Класифікатором професій ДК 003:2010 — графу 14 не заповнено",
                    item.name
                ),
            ));
        } else if !profession_code_valid(&code) {
            self.warnings.push(Notice::new(
                PayrollFormNotice::D5ProfessionCodeMissing,
                format!(
                    "Д5: код «{code}» посади «{}» не відповідає формату Класифікатора професій (XXXX або XXXX.X) — графу 14 не заповнено",
                    item.name
                ),
            ));
            code.clear();
        }
        Ok(PositionCols {
            profession: profession.map_or_else(|| item.name.clone(), |p| p.name),
            code,
            position: item.name,
        })
    }

    fn labour_row(
        &mut self,
        emp: &Employee,
        info: &PersonInfo,
        position: Option<Id>,
    ) -> Result<D5Row> {
        let category = if emp.employment.is_combo() { 2 } else { 1 };
        let mut row = self.base_row(emp, info, category);
        if category == 2 {
            row.internal_combo = Some(emp.employment == EmploymentType::InternalCombo);
        }
        let cols = self.position_cols(emp, position)?;
        row.profession = cols.profession;
        row.profession_code = cols.code;
        row.position = cols.position;
        Ok(row)
    }

    /// HR events of an employee in the month: hire, transfer and dismissal orders, or the
    /// card dates when no hire order was ever posted.
    fn hr_events(&self, org: &Id, emp: &Employee) -> Result<Vec<HrEvent>> {
        let records = self
            .ctx
            .info_history(HR_REGISTER, Some(org), &[&emp.id.to_string()])?;
        let card_hire = crate::hr::card_hire_applies(emp, &records.iter().collect::<Vec<_>>())?;
        let mut out = Vec::new();
        for r in &records {
            // saturate: a value the program wrote itself (an id, an amount of its own JSON): an unreadable one is treated as absent
            let v = r.value.as_object().cloned().unwrap_or_default();
            let (kind, date) = match TermsEvent::parse(&v.text_at(HrTermsRecord::F.event)?) {
                Some(TermsEvent::Hire) => (HrKind::Hire, r.period),
                Some(TermsEvent::Transfer) => (HrKind::Transfer, r.period),
                // The register keeps the day after the last working day.
                Some(TermsEvent::Dismissal) => match r.period.pred_opt() {
                    Some(d) => (HrKind::Dismissal, d),
                    None => continue,
                },
                None => continue,
            };
            if !self.p.contains(date) {
                continue;
            }
            let doc = match &r.recorder {
                Some(id) => Some(self.ctx.document(id)?),
                None => None,
            };
            out.push(HrEvent {
                date,
                kind,
                doc,
                position: v.get_id("position")?,
                division: v.get_id("division")?,
            });
        }
        if card_hire {
            // The hire of the card is the first version of the employment: its date, position and
            // division come from the timeline, not from the fields of the card.
            let tl = Timeline::load(self.ctx, org, emp)?;
            if let Some(first) = tl.segments.iter().find(|s| s.source.is_none())
                && self.p.contains(first.from)
            {
                let dims = tl.dims_on(emp, first.from).into_value();
                out.push(HrEvent {
                    date: first.from,
                    kind: HrKind::Hire,
                    doc: None,
                    position: dims.position,
                    division: dims.division,
                });
            }
            let dismissal_ordered = out.iter().any(|e| e.kind == HrKind::Dismissal);
            if !dismissal_ordered && let Some(d) = self.in_month(emp.dismissal_date) {
                out.push(HrEvent {
                    date: d,
                    kind: HrKind::Dismissal,
                    doc: None,
                    position: None,
                    division: None,
                });
            }
        }
        // A dismissal sorts before a hire on the same day, so it closes the previous contract
        // first.
        out.sort_by_key(|e| {
            (
                e.date,
                match e.kind {
                    HrKind::Dismissal => 0,
                    HrKind::Hire => 1,
                    HrKind::Transfer => 2,
                },
            )
        });
        Ok(out)
    }

    fn labour(&mut self, org: &Id, emp: &Employee, info: &PersonInfo) -> Result<()> {
        let events = self.hr_events(org, emp)?;
        if events.is_empty() {
            return Ok(());
        }
        let tl = Timeline::load(self.ctx, org, emp)?;
        // The index of the row of a contract that started in the month and is not closed yet.
        let mut open: Option<usize> = None;
        for e in events {
            let doc_text = e
                .doc
                .as_ref()
                .map(|d| order_text(&d.number, d.date))
                // saturate: the books have nothing for this key, so its cell in the form is 0
                .unwrap_or_default();
            match e.kind {
                HrKind::Hire => {
                    let mut row = self.labour_row(emp, info, e.position)?;
                    row.start = Some(e.date);
                    row.document = doc_text.clone();
                    if let Some(d) = &e.doc {
                        row.new_workplace = d.header.get_date("newWorkplaceDate")?;
                    } else {
                        // This is the one question about a hire without an order: the card warns
                        // with the same code (`hr.employee_hired_by_card_only`).
                        self.warnings.push(Notice::new(
                            HrCardNotice::EmployeeHiredByCardOnly,
                            format!(
                                "Д5: прийняття «{}» з {} записано лише в картці працівника — графу 16 (наказ) не заповнено; проведіть документ «Прийняття на роботу»",
                                emp.name,
                                kernel::format_date_ua(e.date)
                            ),
                        ));
                    }
                    self.rows.push(row);
                    open = Some(self.rows.len() - 1);
                }
                HrKind::Transfer => {
                    let before = e
                        .date
                        .pred_opt()
                        .and_then(|d| tl.terms_on(d).map(OnDate::into_value));
                    let Some(before) = before else {
                        continue;
                    };
                    let moved = before.position != e.position || before.division != e.division;
                    if !moved {
                        // A change of salary or rate alone is not an event of Д5.
                        continue;
                    }
                    let mut row = self.labour_row(emp, info, e.position)?;
                    row.transfer = true;
                    row.start = Some(e.date);
                    row.document = doc_text;
                    self.rows.push(row);
                }
                HrKind::Dismissal => {
                    let (termination, ground_given) = match &e.doc {
                        Some(d) => {
                            let basis = DismissalBasis::parse(
                                &d.header.text_at(DismissalHeader::F.basis_code)?,
                            );
                            let reason = d.header.text_at(DismissalHeader::F.reason)?;
                            match basis.and_then(termination_text) {
                                Some(t) => (t.to_string(), true),
                                None => (reason.trim().to_string(), !reason.trim().is_empty()),
                            }
                        }
                        None => (String::new(), false),
                    };
                    if !ground_given {
                        self.warnings.push(Notice::new(
                            PayrollFormNotice::D5DismissalGroundMissing,
                            format!(
                                "Д5: для звільнення «{}» {} не вказано статтю звільнення — графу 17 не заповнено",
                                emp.name,
                                kernel::format_date_ua(e.date)
                            ),
                        ));
                    }
                    let idx = match open.take() {
                        Some(i) if self.rows[i].start.is_some_and(|s| s <= e.date) => i,
                        _ => {
                            let position = tl
                                .last_terms(e.date)
                                .map(OnDate::into_value)
                                .and_then(|t| t.position);
                            let row = self.labour_row(emp, info, position)?;
                            self.rows.push(row);
                            self.rows.len() - 1
                        }
                    };
                    let row = &mut self.rows[idx];
                    row.end = Some(e.date);
                    row.termination = termination;
                    row.document = join_docs(&row.document, &doc_text);
                }
            }
        }
        Ok(())
    }

    /// Civil-law contracts that start or end in the month (category 3, or category 9 for a gig
    /// contract: Порядок № 4 у ред. № 243, розділ II, підрозділ 2, п. 5, графа 07).
    fn gph(
        &mut self,
        emp: &Employee,
        info: &PersonInfo,
        contracts: &[CatalogItem],
        labour: &[(Employee, Timeline)],
    ) -> Result<()> {
        for c in contracts {
            if c.data.get_id("employee")? != Some(emp.id) {
                continue;
            }
            let (Some(from), Some(to)) = (c.data.get_date("from")?, c.data.get_date("to")?) else {
                continue;
            };
            let start = self.in_month(Some(from));
            let end = self.in_month(Some(to));
            if start.is_none() && end.is_none() {
                continue;
            }
            let gig = emp.employment == EmploymentType::Gig;
            let mut row = self.base_row(emp, info, if gig { GIG_CATEGORY } else { 3 });
            row.start = start;
            row.end = end;
            // Category 3 only, графа 06: the same person also works here under a labour contract
            // during this contract (in the reported month).
            if !gig {
                let (a, b) = (from.max(self.p.first_day()), to.min(self.p.last_day()));
                let key = emp.person_key();
                row.also_employee = Some(
                    labour
                        .iter()
                        .any(|(e, tl)| e.person_key() == key && tl.employed_any(a, b)),
                );
            }
            let number = c.data.text_at(GphContractData::F.number)?;
            let title = if gig {
                "Гіг-контракт"
            } else {
                "Договір"
            };
            row.document = match c.data.get_date("date")? {
                Some(d) => format!("{title} № {number} від {}", kernel::format_date_ua(d)),
                None => format!("{title} № {number}"),
            };
            if end.is_some() {
                row.termination = if gig {
                    gig_termination_text(GigTermination::parse(
                        &c.data.text_at(GphContractData::F.gig_termination)?,
                    ))
                } else {
                    "закінчення строку дії цивільно-правового договору"
                }
                .into();
            }
            self.rows.push(row);
        }
        Ok(())
    }

    /// Maternity leaves and leaves to care for a child that start or end in the month
    /// (categories 4, 5, 6). Consecutive documents of the same category (a prolongation of
    /// the maternity leave, a leave continued by a new order) are one leave.
    fn leaves(
        &mut self,
        emp: &Employee,
        info: &PersonInfo,
        docs: &[(u8, NaiveDate, NaiveDate, String)],
    ) {
        let mut by_cat: BTreeMap<u8, Vec<(NaiveDate, NaiveDate, String)>> = BTreeMap::new();
        for (cat, from, to, text) in docs {
            by_cat
                .entry(*cat)
                .or_default()
                .push((*from, *to, text.clone()));
        }
        for (cat, mut list) in by_cat {
            list.sort();
            let mut merged: Vec<(NaiveDate, NaiveDate, String, String)> = Vec::new();
            for (from, to, text) in list {
                match merged.last_mut() {
                    Some(m) if m.1.succ_opt().is_some_and(|n| from <= n) => {
                        if to > m.1 {
                            m.1 = to;
                            m.3 = text;
                        }
                    }
                    _ => merged.push((from, to, text.clone(), text)),
                }
            }
            for (from, to, first_doc, last_doc) in merged {
                let start = self.in_month(Some(from));
                let end = self.in_month(Some(to));
                if start.is_none() && end.is_none() {
                    continue;
                }
                let mut row = self.base_row(emp, info, cat);
                row.start = start;
                row.end = end;
                row.document = match (start, end) {
                    (Some(_), Some(_)) => join_docs(&first_doc, &last_doc),
                    (Some(_), None) => first_doc,
                    _ => last_doc,
                };
                self.rows.push(row);
            }
        }
    }
}

/// Posted leave documents that make Д5 rows, by employee: `(category, from, to, document)`.
type LeaveDocs = BTreeMap<Id, Vec<(u8, NaiveDate, NaiveDate, String)>>;

fn leave_documents(ctx: &ReadCtx<'_>, org: &Id) -> Result<LeaveDocs> {
    let types: Vec<String> = [doc_types::VACATION, doc_types::MATERNITY_LEAVE]
        .into_iter()
        .filter(|t| ctx.app().document_meta(t).is_some())
        .map(str::to_string)
        .collect();
    let mut out: LeaveDocs = BTreeMap::new();
    if types.is_empty() {
        return Ok(out);
    }
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(types),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    for d in docs {
        let category = if d.doc_type == doc_types::MATERNITY_LEAVE {
            MATERNITY_CATEGORY
        } else {
            let kind = d.header.text_at(VacationHeader::F.vacation_kind)?;
            match LEAVE_CATEGORIES.iter().find(|(k, _)| *k == kind) {
                Some((_, c)) => *c,
                None => continue,
            }
        };
        let (Some(emp), Some(from), Some(to)) = (
            d.header.get_id("employee")?,
            d.header.get_date("startDate")?,
            d.header.get_date("endDate")?,
        ) else {
            continue;
        };
        let mut text = order_text(&d.number, d.date);
        if category == MATERNITY_CATEGORY {
            let certificate = d.header.text_at(MaternityLeaveHeader::F.certificate)?;
            if !certificate.trim().is_empty() {
                text = format!("{text}, листок непрацездатності № {}", certificate.trim());
            }
        }
        out.entry(emp).or_default().push((category, from, to, text));
    }
    Ok(out)
}

/// A hire onto a new workplace, for Д1 графа 24 «Ознака нового робочого місця»: the first day of
/// work and the number of months the mark stays, counting the month of the hire. That number is the
/// norm `payroll.new_workplace_mark_months` in force on that day.
///
/// The variant in force. The Порядок (розд. II, підрозд. 2, п. 1, Д1) does not explain the column;
/// the form has «24. Ознака нового робочого місця (1 — так, 0 — ні)». In practice (лист ПФУ від
/// 21.08.2014 № 21841/05-10 about the former single ESV report; consultations of 2025–2026) it is
/// marked for 2 years after a person is employed on a new workplace, the same workplace whose
/// creation date goes to Д5 графа 18 (field `newWorkplaceDate` of the hire order). The other
/// reading is only the month of the hire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewWorkplace {
    pub start: NaiveDate,
    pub months: u32,
}

/// Employees hired onto a new workplace (a posted order «Прийняття на роботу» with «Дата створення
/// нового робочого місця») and their first day of work. For each employee record it takes the
/// latest such hire, with the months of [`NEW_WORKPLACE_MARK_MONTHS`] on that day.
pub fn new_workplace_hires(ctx: &ReadCtx<'_>, org: &Id) -> Result<BTreeMap<Id, NewWorkplace>> {
    let mut starts: BTreeMap<Id, NaiveDate> = BTreeMap::new();
    if ctx.app().document_meta(doc_types::HIRE).is_none() {
        return Ok(BTreeMap::new());
    }
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![doc_types::HIRE.to_string()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    for d in docs {
        let (Some(emp), Some(start), Some(_)) = (
            d.header.get_id("employee")?,
            d.header.get_date("startDate")?,
            d.header.get_date("newWorkplaceDate")?,
        ) else {
            continue;
        };
        let e = starts.entry(emp).or_insert(start);
        *e = (*e).max(start);
    }
    let mut out = BTreeMap::new();
    for (emp, start) in starts {
        // For a hire before 21.08.2014 (лист ПФУ № 21841/05-10) the norm is not in force, so there
        // is no mark of a new workplace.
        if let Some(months) = NEW_WORKPLACE_MARK_MONTHS.on(ctx, start)? {
            out.insert(emp, NewWorkplace { start, months });
        }
    }
    Ok(out)
}

/// Whether Д1 графа 24 is set in month `p` for a person hired onto a new workplace. It is set in
/// the month of the hire and the next [`NewWorkplace::months`] − 1 months.
pub fn new_workplace_in(w: NewWorkplace, p: Period) -> bool {
    let n = Period::of(w.start).months_until(p);
    u32::try_from(n).is_ok_and(|n| n < w.months)
}

/// Marks a transfer from the main place of work to a combined job or back (Порядок № 4, розд. II
/// підрозд. 2 п. 5: «таке переведення відображається двома рядками, в яких зазначається графа 07
/// «Категорія особи» 1 або 2 з датою закінчення та графа 07 «Категорія особи» 2 або 1 з датою
/// початку. Графа 12 зазначається «1 — так» для обох рядків»). The main place and the combined job
/// are two employee records here, so a transfer is the end of the labour relations of category 1
/// (2) of a person and the start of category 2 (1) of the same person on the next day. Both rows
/// get графа 12 = 1, and the ending row gets no ground of termination (the Порядок asks for it «під
/// час звільнення»). The accountant is told, so that a real dismissal and a new hire are not
/// mistaken for a transfer. A transfer to the main place requires that no relations of category 1
/// are unfinished (the same п. 5); otherwise there is a warning.
fn mark_transfers_between_main_and_combo(
    rows: &mut [D5Row],
    employees: &[Employee],
    labour: &[(Employee, Timeline)],
    warnings: &mut Vec<Notice>,
) {
    let key_of = |id: &Id| {
        employees
            .iter()
            .find(|e| &e.id == id)
            .map(Employee::person_key)
    };
    let labour_cat = |c: u8| c == 1 || c == 2;
    let mut pairs = Vec::new();
    for (i, a) in rows.iter().enumerate() {
        let (Some(end), true) = (a.end, labour_cat(a.category)) else {
            continue;
        };
        let Some(next) = end.succ_opt() else {
            continue;
        };
        let key = key_of(&a.employee);
        if let Some(j) = rows.iter().position(|b| {
            labour_cat(b.category)
                && b.category != a.category
                && b.employee != a.employee
                && b.start == Some(next)
                && key.is_some()
                && key_of(&b.employee) == key
        }) {
            pairs.push((i, j, next));
        }
    }
    for (i, j, next) in pairs {
        let (from, to) = (rows[i].category, rows[j].category);
        rows[i].transfer = true;
        rows[i].termination.clear();
        rows[j].transfer = true;
        let name = rows[i].name.clone();
        warnings.push(Notice::new(PayrollFormNotice::D5TransferBetweenPlaces, format!(
            "Д5: «{name}» — закінчення трудових відносин за категорією {from} {} і початок за категорією {to} {} відображено як переведення {}: графа 12 = 1 в обох рядках, графу 17 не заповнено (Порядок № 4, розд. II, підрозд. 2, п. 5). Якщо це звільнення й нове прийняття, а не переведення, — виправте рядки Д5 перед поданням",
            // saturate: a document that names no period of its own applies to the month of the form
            // or of the document (the register's rule)
            kernel::format_date_ua(next.pred_opt().unwrap_or(next)),
            kernel::format_date_ua(next),
            if to == 1 { "із сумісництва на основне місце роботи" } else { "з основного місця роботи на сумісництво" },
        )));
        if to == 1 {
            let key = key_of(&rows[j].employee);
            let other_main = labour.iter().any(|(e, tl)| {
                e.id != rows[j].employee
                    && e.is_main()
                    && Some(e.person_key()) == key
                    && tl.is_employed_on(next)
            });
            if other_main {
                warnings.push(Notice::new(PayrollFormNotice::D5MainPlaceTaken, format!(
                    "Д5: «{name}» переведено на основне місце роботи {}, але в особи є незакінчені трудові відносини за категорією 1 — переведення на основне місце можливе лише без них (Порядок № 4, розд. II, підрозд. 2, п. 5)",
                    kernel::format_date_ua(next),
                )));
            }
        }
    }
}

/// Builds annex Д5 of an organization for a month.
pub fn build(ctx: &ReadCtx<'_>, org: &Id, p: Period) -> Result<D5> {
    let mut b = Builder {
        ctx,
        p,
        rows: Vec::new(),
        warnings: Vec::new(),
        positions: BTreeMap::new(),
    };
    let employees = Employee::list(ctx, org)?;
    let mut labour: Vec<(Employee, Timeline)> = Vec::new();
    for e in &employees {
        if !e.employment.is_contractor() {
            labour.push((e.clone(), Timeline::load(ctx, org, e)?));
        }
    }
    let contracts = if ctx.app().catalog_meta(GPH_CONTRACT).is_some() {
        ctx.catalog_items(GPH_CONTRACT, Some(org))?
    } else {
        Vec::new()
    };
    let leaves = leave_documents(ctx, org)?;
    for emp in &employees {
        let info = PersonInfo::of(ctx, emp)?;
        let before = b.rows.len();
        if emp.employment.is_contractor() {
            b.gph(emp, &info, &contracts, &labour)?;
        } else {
            b.labour(org, emp, &info)?;
            if let Some(list) = leaves.get(&emp.id) {
                b.leaves(emp, &info, list);
            }
        }
        if b.rows.len() > before && info.rnokpp.trim().is_empty() {
            b.warnings.push(Notice::new(
                PayrollFormNotice::D5RnokppMissing,
                format!(
                    "Д5: у «{}» не вказано РНОКПП (або серію й номер паспорта) — графа 08 обов'язкова",
                    emp.name
                ),
            ));
        }
    }
    let mut rows = b.rows;
    mark_transfers_between_main_and_combo(&mut rows, &employees, &labour, &mut b.warnings);
    sort_rows(&mut rows);
    Ok(D5 {
        rows,
        warnings: b.warnings,
    })
}

/// Sorts the rows by person (surname, name, РНОКПП) and within a person by the event, with a row to
/// exclude before the row that replaces it (Порядок № 4, розд. II, підрозд. 3, п. 7, абз. 5: «в
/// першому рядку … «1» — рядок на виключення, а в другому — «0» — рядок на введення»).
fn sort_rows(rows: &mut [D5Row]) {
    let excluded_first = |r: &D5Row| r.mark != Some(RowMark::Exclude);
    rows.sort_by_cached_key(|r| {
        (
            engine::catalog::uk_sort_key(&r.last_name),
            engine::catalog::uk_sort_key(&r.first_name),
            r.rnokpp.clone(),
            excluded_first(r),
            r.event_date(),
            r.category,
        )
    });
}

/// Д5 of a «Звітний новий» or «Уточнюючий» package has only the rows that correct what was filed
/// (Порядок № 4, розд. II, підрозд. 2, п. 5, рядки 012, 013: Д5 «містить виключно коригування даних
/// відповідно до передбаченого для цього додатка порядку коригування рядків (пункт 7 підрозділу 3
/// цього розділу)»; підрозд. 3, п. 7, абз. 3–5): a row of `current` the tax office does not hold is
/// entered (графа 20 = 0); a row of `filed` that the books no longer give is excluded with all its
/// graphs repeated (графа 20 = 1); a changed row is both. Rows that are the same in both are not
/// repeated, and when nothing is left, Д5 is not filed with the package (підрозд. 3, п. 3, абз. 3;
/// п. 9: «додатки, інформація щодо яких не коригується, у рядку 06 не вказуються та відповідно не
/// подаються»).
pub fn corrections(current: &[D5Row], filed: &[D5Row]) -> Vec<D5Row> {
    let mut held: Vec<Option<(RowKey, &D5Row)>> =
        filed.iter().map(|r| Some((r.key(), r))).collect();
    let mut out = Vec::new();
    for r in current {
        let key = r.key();
        match held
            .iter()
            .position(|h| h.as_ref().is_some_and(|(k, _)| *k == key))
        {
            Some(i) => held[i] = None,
            None => out.push(D5Row {
                mark: Some(RowMark::Enter),
                ..r.clone()
            }),
        }
    }
    out.extend(held.into_iter().flatten().map(|(_, r)| D5Row {
        mark: Some(RowMark::Exclude),
        ..r.clone()
    }));
    sort_rows(&mut out);
    out
}

/// Д5 of a package in the state of `req`: a «Звітний» keeps every row of the period; a «Звітний
/// новий» or «Уточнюючий» keeps only the [`corrections`] of the rows filed for the period
/// ([`filed_rows`]). Returns the remark for the accountant when the books give Д5 rows but none
/// of them corrects anything — Д5 is then left out of the package.
pub fn correct_for_state(
    ctx: &ReadCtx<'_>,
    req: &regforms::FillRequest,
    main_form: &str,
    d5_form: &str,
    mark_tag: &str,
    labour: &mut D5,
) -> Result<Option<Notice>> {
    if req.state == regforms::DocState::Original {
        return Ok(None);
    }
    let Some(filed) = filed_rows(ctx, &req.org, main_form, d5_form, mark_tag, &req.period)? else {
        return Ok(None);
    };
    let had = !labour.rows.is_empty();
    labour.rows = corrections(&labour.rows, &filed);
    Ok((had && labour.rows.is_empty()).then(|| {
        Notice::new(
            PayrollFormNotice::CorrectiveD5Unchanged,
            format!(
                "Д5 у розрахунку «{}» не подається: рядки трудових відносин за {} збігаються з поданими раніше, коригувати нічого (Порядок № 4, розд. II, підрозд. 3, п. 3, 9)",
                req.state.label(),
                req.period.label()
            ),
        )
    }))
}

/// A cell of a filed table as text (`""` when the cell is absent). [`regforms::filed::read_form`]
/// reads every value of a file as text.
fn filed_cell(data: &regforms::FormData, tag: &str, n: u32) -> String {
    match data.rows.get(tag).and_then(|c| c.get(&n)) {
        Some(regforms::FieldValue::Text(s)) => s.trim().to_string(),
        Some(regforms::FieldValue::Number(d)) => d.to_string(),
        Some(regforms::FieldValue::Date(d)) => d.format("%d%m%Y").to_string(),
        Some(regforms::FieldValue::Flag(b)) => if *b { "1" } else { "" }.to_string(),
        None => String::new(),
    }
}

/// The rows of a filed Д5 file `file` (`T1RXXXXG…` by `ROWNUM`) with their «Ознака (0,1)»
/// (`mark_tag`). A file that chekchek wrote passes its XSD. A date or a category that cannot be
/// read is an error that names the file, not a silently changed row.
fn filed_annex_rows(data: &regforms::FormData, mark_tag: &str, file: &str) -> Result<Vec<D5Row>> {
    let mut numbers: Vec<u32> = data
        .rows
        .iter()
        .filter(|(tag, _)| tag.starts_with("T1RXXXXG"))
        .flat_map(|(_, cells)| cells.keys().copied())
        .collect();
    numbers.sort_unstable();
    numbers.dedup();
    let unreadable = |n: u32, tag: &str, v: &str| {
        Error::business(format!(
            "Д5 поданого розрахунку (файл {file}), рядок {n}: значення «{v}» у {tag} не прочитано"
        ))
    };
    let date = |n: u32, tag: &str, s: String| -> Result<Option<NaiveDate>> {
        if s.is_empty() {
            return Ok(None);
        }
        match NaiveDate::parse_from_str(&s, "%d%m%Y") {
            Ok(d) => Ok(Some(d)),
            Err(_) => Err(unreadable(n, tag, &s)),
        }
    };
    let flag = |s: String| match s.as_str() {
        "" => None,
        v => Some(v == "1"),
    };
    let mut out = Vec::new();
    for n in numbers {
        let cell = |tag: &str| filed_cell(data, tag, n);
        let (last_name, first_name, middle_name) = (
            cell("T1RXXXXG91S"),
            cell("T1RXXXXG92S"),
            cell("T1RXXXXG93S"),
        );
        let category_text = cell("T1RXXXXG7");
        let category: u8 = match category_text.parse() {
            Ok(c) => c,
            Err(_) => return Err(unreadable(n, "T1RXXXXG7", &category_text)),
        };
        out.push(D5Row {
            employee: Id::from_u128(0),
            name: [&last_name, &first_name, &middle_name]
                .iter()
                .filter(|s| !s.is_empty())
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(" "),
            citizen: cell("T1RXXXXG5") == "1",
            rnokpp: cell("T1RXXXXG8S"),
            last_name,
            first_name,
            middle_name,
            category,
            also_employee: flag(cell("T1RXXXXG6")),
            internal_combo: flag(cell("T1RXXXXG11")),
            transfer: cell("T1RXXXXG12") == "1",
            start: date(n, "T1RXXXXG101D", cell("T1RXXXXG101D"))?,
            end: date(n, "T1RXXXXG102D", cell("T1RXXXXG102D"))?,
            profession: cell("T1RXXXXG13S"),
            profession_code: cell("T1RXXXXG14S"),
            position: cell("T1RXXXXG15S"),
            document: cell("T1RXXXXG16S"),
            termination: cell("T1RXXXXG17S"),
            new_workplace: date(n, "T1RXXXXG18D", cell("T1RXXXXG18D"))?,
            mark: match cell(mark_tag).as_str() {
                "0" => Some(RowMark::Enter),
                "1" => Some(RowMark::Exclude),
                _ => None,
            },
        });
    }
    Ok(out)
}

/// The Д5 rows that the tax office holds for `period`, read from the files of the journal of
/// submissions: all filed (not rejected) packages of the report `main_form` for that period are
/// applied in filing order. The «Звітний» gives the rows of its annex `d5_form`. Every «Звітний
/// новий» and «Уточнюючий» enters its rows with графа 20 = 0 and excludes those with 1 (Порядок
/// № 4, розд. II, підрозд. 3, п. 7, 8: «поданими … вважаються всі прийняті … Розрахунки ЮО з типом
/// «Звітний» та «Звітний новий», тобто первинні дані та всі проведені коригування»). A corrective
/// annex without графа 20 (made earlier with the full rows of the month) replaces the rows. `None`
/// if nothing of the period was filed, so there is nothing to correct.
pub fn filed_rows(
    ctx: &ReadCtx<'_>,
    org: &Id,
    main_form: &str,
    d5_form: &str,
    mark_tag: &str,
    period: &regforms::ReportPeriod,
) -> Result<Option<Vec<D5Row>>> {
    let mut held: Option<Vec<D5Row>> = None;
    for package in regforms::journal::filed_packages(ctx, org, &[main_form])? {
        let Some((main, _)) = package.iter().find(|(s, _)| s.id == s.package_id) else {
            continue;
        };
        if main.period != *period {
            continue;
        }
        let state = main.state;
        let mut rows = Vec::new();
        for (s, bytes) in package.iter().filter(|(s, _)| s.form == d5_form) {
            let data = regforms::filed::read_form(&s.form, bytes).map_err(|e| {
                Error::business(format!(
                    "Д5 поданого розрахунку (файл {}) не прочитано: {e}",
                    s.file_name
                ))
            })?;
            rows.extend(filed_annex_rows(&data, mark_tag, &s.file_name)?);
        }
        if state == regforms::DocState::Original {
            held = Some(
                rows.into_iter()
                    .map(|r| D5Row { mark: None, ..r })
                    .collect(),
            );
            continue;
        }
        let base = held.get_or_insert_with(Vec::new);
        if !rows.is_empty() && rows.iter().all(|r| r.mark.is_none()) {
            *base = rows;
            continue;
        }
        for r in rows {
            match r.mark {
                Some(RowMark::Exclude) => {
                    let key = r.key();
                    if let Some(i) = base.iter().position(|b| b.key() == key) {
                        base.remove(i);
                    }
                }
                _ => base.push(D5Row { mark: None, ..r }),
            }
        }
    }
    Ok(held)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profession_codes_follow_the_xsd_pattern() {
        for ok in ["2411", "2411.2", "4115", "0110", "0310.1", "9999"] {
            assert!(profession_code_valid(ok), "{ok}");
        }
        for bad in [
            "", "241", "24111", "2411.0", "2411.", "0010", "0410", "24a1", "2411.12",
        ] {
            assert!(!profession_code_valid(bad), "{bad}");
        }
    }

    #[test]
    fn every_dismissal_ground_has_the_wording_of_the_law() {
        // Every value of `basisCode` (a value per point of the law) has a wording, except «other»,
        // whose wording is the text of the order (field `reason`).
        for b in DismissalBasis::ALL
            .iter()
            .copied()
            .filter(|b| *b != DismissalBasis::Other)
        {
            let text = termination_text(b).unwrap_or_else(|| panic!("{}", b.code()));
            assert!(text.contains("стат"), "{}: {text}", b.code());
        }
        assert_eq!(termination_text(DismissalBasis::Other), None);
    }

    fn row(last: &str, start: Option<NaiveDate>, document: &str) -> D5Row {
        D5Row {
            employee: Id::from_u128(1),
            name: last.into(),
            citizen: true,
            rnokpp: "3000000406".into(),
            last_name: last.into(),
            first_name: "Олег".into(),
            middle_name: String::new(),
            category: 1,
            also_employee: None,
            internal_combo: None,
            transfer: false,
            start,
            end: None,
            profession: "Комірник".into(),
            profession_code: "4131".into(),
            position: "Комірник".into(),
            document: document.into(),
            termination: String::new(),
            new_workplace: None,
            mark: None,
        }
    }

    #[test]
    fn corrections_enter_new_rows_exclude_filed_ones_and_keep_nothing_unchanged() {
        let d = |day| NaiveDate::from_ymd_opt(2026, 10, day);
        let a = row("Андрієнко", d(5), "Наказ № 1-к від 05.10.2026");
        let b = row("Бойко", d(1), "Наказ № 2-к від 01.10.2026");
        // The same rows give nothing to correct.
        assert!(corrections(&[a.clone(), b.clone()], &[a.clone(), b.clone()]).is_empty());
        // A missed row is entered (0), a row filed by mistake is excluded (1).
        let c = row("Василенко", d(12), "Наказ № 3-к від 12.10.2026");
        let out = corrections(&[a.clone(), c.clone()], &[a.clone(), b.clone()]);
        let marks: Vec<(&str, Option<RowMark>)> =
            out.iter().map(|r| (r.last_name.as_str(), r.mark)).collect();
        assert_eq!(
            marks,
            vec![
                ("Бойко", Some(RowMark::Exclude)),
                ("Василенко", Some(RowMark::Enter)),
            ]
        );
        // A changed row: the filed one excluded first, then the right one entered.
        let a2 = row("Андрієнко", d(6), "Наказ № 1-к від 05.10.2026");
        let out = corrections(std::slice::from_ref(&a2), std::slice::from_ref(&a));
        assert_eq!(out.len(), 2);
        assert_eq!((out[0].start, out[0].mark), (d(5), Some(RowMark::Exclude)));
        assert_eq!((out[1].start, out[1].mark), (d(6), Some(RowMark::Enter)));
        // Texts are compared as written to the file (trimmed).
        let mut spaced = a.clone();
        spaced.position = " Комірник ".into();
        assert!(corrections(&[spaced], &[a]).is_empty());
    }

    #[test]
    fn documents_are_joined_once() {
        assert_eq!(join_docs("Наказ № 1", ""), "Наказ № 1");
        assert_eq!(join_docs("", "Наказ № 2"), "Наказ № 2");
        assert_eq!(join_docs("Наказ № 1", "Наказ № 1"), "Наказ № 1");
        assert_eq!(join_docs("Наказ № 1", "Наказ № 2"), "Наказ № 1; наказ № 2");
    }
}
