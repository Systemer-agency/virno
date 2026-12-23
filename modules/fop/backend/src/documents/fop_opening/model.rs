//! «Вступні дані єдиного податку» as a structure: the header [`OpeningHeader`], the income by
//! quarters [`OpeningQuarterLine`] and ЄСВ за себе by months [`OpeningEsvLine`]. The metadata of
//! the form is generated from them.

use engine::prelude::*;
use engine::typed::{DocFields, DocTables, DocTotals, FieldEnum};

use crate::model::status::EsvExemption;
use crate::model::visibility::{for_fop, for_fop_groups_1_2, for_group_3};

engine::document_kind!(
    /// «Вступні дані єдиного податку».
    pub Opening = "fop.opening"
);
engine::typed_document!(Opening => header = OpeningHeader, tables = OpeningTables, totals = OpeningTotals);

/// A quarter of the year before the start of accounting.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Quarter {
    #[value(code = "1", label = "I квартал")]
    Q1,
    #[value(code = "2", label = "II квартал")]
    Q2,
    #[value(code = "3", label = "III квартал")]
    Q3,
    #[value(code = "4", label = "IV квартал")]
    Q4,
}

impl Quarter {
    /// The last month of the quarter.
    pub fn last_month(self) -> kernel::Month {
        match self {
            Quarter::Q1 => kernel::Month::MARCH,
            Quarter::Q2 => kernel::Month::JUNE,
            Quarter::Q3 => kernel::Month::SEPTEMBER,
            Quarter::Q4 => kernel::Month::DECEMBER,
        }
    }

    /// The number of the quarter (1–4).
    pub fn number(self) -> u32 {
        match self {
            Quarter::Q1 => 1,
            Quarter::Q2 => 2,
            Quarter::Q3 => 3,
            Quarter::Q4 => 4,
        }
    }
}

/// The header of «Вступні дані єдиного податку».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct OpeningHeader {
    #[field(
        label = "Попередній звітний період",
        read_only,
        computed,
        hint = "Визначається за датою документа — першим днем обліку в програмі",
        facet = "Податки",
        meta = |f: engine::meta::FieldMeta| f.applies(for_group_3())
    )]
    pub prev_period: Option<String>,
    #[field(
        label = "На єдиному податку з",
        hint = "Дата, з якої діє єдиний податок у році початку обліку. ФОП груп 1–2, зареєстрований цього року, — перше число місяця, наступного за місяцем державної реєстрації (ПКУ пп. 298.1.2 абз. 1); група 3 — день державної реєстрації. Перехід із загальної системи — перше число кварталу переходу (пп. 298.1.4). На єдиному податку з минулих років — 1 січня або порожньо. За місяці до цієї дати єдиний податок не нараховується; військовий збір нового ФОП груп 1–2 — з місяця державної реєстрації (пп. 1.15 п. 16¹ підрозд. 10 розд. XX)",
        facet = "Податки"
    )]
    pub single_from: Option<Date>,
    /// The hint names the rows of the payer's form ([`super::texts`]).
    #[field(
        label = "ЄП за попередній звітний період, грн",
        hint = "Єдиний податок, нарахований у декларації за останній звітний період до початку обліку",
        facet = "Податки",
        default,
        meta = super::texts::single_tax
    )]
    pub single_tax: Amount,
    /// The hint names the rows of the payer's form ([`super::texts`]).
    #[field(
        label = "ВЗ за попередній звітний період, грн",
        hint = "Військовий збір, нарахований у декларації за останній звітний період до початку обліку",
        facet = "Податки",
        default,
        meta = super::texts::military_levy
    )]
    pub military_levy: Amount,
    #[field(
        label = "ЄП кварталу початку обліку, нарахований до старту, грн",
        hint = "Єдиний податок з доходу місяців кварталу початку обліку до старту, уже нарахований попередньою програмою (його внесено у вступний залишок 641 «Єдиний податок»). Закриття кварталу нарахує лише різницю, щоб податок не було нараховано вдруге (НП(С)БО 16 — витрати періоду, якому належать)",
        facet = "Податки",
        default,
        meta = |f: engine::meta::FieldMeta| f.applies(for_group_3())
    )]
    pub start_quarter_single_tax: Amount,
    #[field(
        label = "ВЗ кварталу початку обліку, нарахований до старту, грн",
        hint = "Військовий збір з доходу місяців кварталу початку обліку до старту, уже внесений у вступний залишок 642",
        facet = "Податки",
        default,
        meta = |f: engine::meta::FieldMeta| f.applies(for_group_3())
    )]
    pub start_quarter_military_levy: Amount,
    #[field(
        label = "Платник ЄСВ за себе з",
        hint = "Дата державної реєстрації ФОП, якщо вона в цьому році до початку обліку; інакше 1 січня. Місяць реєстрації — повний мінімальний внесок (п. 5 ч. 1 ст. 1, п. 3 ч. 1 ст. 7 Закону № 2464-VI). Порожньо — програма визначить за податковим статусом",
        facet = "ЄСВ за себе",
        meta = |f: engine::meta::FieldMeta| f.applies(for_fop())
    )]
    pub esv_from: Option<Date>,
    #[field(
        label = "Бази ЄСВ до початку обліку звірено",
        hint = "Позначте, коли бази й звільнення місяців звірено з поданою звітністю чи карткою платника: доти програма попереджає, що ЄСВ за ці місяці взято типовим — мінімальним",
        facet = "ЄСВ за себе",
        meta = |f: engine::meta::FieldMeta| f.applies(for_fop())
    )]
    pub esv_checked: bool,
}

/// Income of a quarter before the start of accounting. The labels are short: a column of amounts is
/// 120 px wide, and both full names would be cut to the same «Дохід за ставк…»; the column hint
/// gives the full name.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct OpeningQuarterLine {
    #[field(label = "Квартал")]
    pub quarter: Quarter,
    /// Texts by payer: [`super::texts::income`].
    #[field(
        label = "Ставка групи",
        hint = "Дохід кварталу за ставкою групи, грн",
        default,
        meta = super::texts::income
    )]
    pub income: Amount,
    /// Texts by payer: [`super::texts::income_excess`].
    #[field(
        label = "Підвищена ставка",
        hint = "Дохід кварталу за підвищеною ставкою, грн",
        default,
        meta = super::texts::income_excess
    )]
    pub income_excess: Amount,
}

/// ЄСВ за себе of a month before the start of accounting.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct OpeningEsvLine {
    #[field(label = "Місяць")]
    pub period: Period,
    #[field(
        label = "База, грн",
        hint = "Сума доходу, з якої сплачено ЄСВ за місяць (графа 2 додатка 1): від мінімальної заробітної плати місяця до 20 її розмірів (ч. 1 ст. 7 Закону № 2464-VI). Типово — мінімальна",
        default
    )]
    pub base: Amount,
    #[field(
        label = "Звільнення",
        default_value(json!(EsvExemption::NotExempt.code())),
        hint = "Місяць, за який ЄСВ за себе не сплачувався: пенсіонер чи особа з інвалідністю, військова служба, роботодавець сплатив не менше мінімального"
    )]
    pub exempt: Option<EsvExemption>,
    #[field(
        label = "ЄСВ, грн",
        read_only,
        computed,
        hint = "22 % бази, не менше мінімального страхового внеску; за місяць звільнення — 0",
        default
    )]
    pub esv: Amount,
}

/// The single tax and military levy of groups 1–2 for a month before the start of accounting: the
/// annual declaration F0103407 includes the advances (розд. II / III) and the levy (ряд. 22) of
/// every month of the year on these groups.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct OpeningFixedLine {
    #[field(label = "Місяць")]
    pub period: Period,
    #[field(
        label = "ЄП місяця, грн",
        hint = "Авансовий внесок ЄП груп 1–2, нарахований за місяць (ставка статусу). 0 — місяць відпустки чи звільнення: за нього не сплачується ні ЄП, ні ВЗ (п. 295.5 ПКУ)",
        default
    )]
    pub month_single_tax: Amount,
    #[field(
        label = "ВЗ місяця, грн",
        hint = "Військовий збір груп 1–2 за місяць — 10 % мінімальної заробітної плати на 1 січня (пп. 1.11 п. 16¹ підрозд. 10 розд. XX ПКУ); 0 — місяць звільнення",
        default
    )]
    pub month_military_levy: Amount,
}

/// The table parts of «Вступні дані єдиного податку».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct OpeningTables {
    #[table(label = "Дохід з початку року до початку обліку")]
    pub quarters: Vec<OpeningQuarterLine>,
    #[table(label = "ЄСВ за себе за місяці до початку обліку", applies(for_fop()))]
    pub esv_months: Vec<OpeningEsvLine>,
    #[table(
        label = "ЄП і ВЗ груп 1–2 за місяці до початку обліку",
        applies(for_fop_groups_1_2())
    )]
    pub fixed_months: Vec<OpeningFixedLine>,
}

/// The totals: the income before the start and ЄСВ of the months.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct OpeningTotals {
    #[field(no_meta, default)]
    pub total: Amount,
    #[field(no_meta, default)]
    pub esv: Amount,
}
