//! «Уточнюючий розрахунок з ПДВ» as a structure: the header [`VatCorrectionHeader`] with the fields
//! the accountant enters and the figures the fill command computes ([`CorrectionFigures`], one
//! block, so the structure is the list of the computed fields), and the tables
//! [`VatCorrectionTables`]: the lines of the return (columns 4, 5, 6) and the storno rows of Д2.
//! The metadata of the form is generated from them.

use engine::prelude::*;
use engine::typed::{DocFields, DocTables, FieldEnum};
use kernel::{FormLine, Month, Share, Year};

use crate::vat_return::domain::lines::VatReturn;

engine::document_kind!(
    /// «Уточнюючий розрахунок з ПДВ» (`vat.correction`). Posting books the fine Dt 948 Ct 641 «ПДВ»
    /// on the date of the calculation. The fill command computes the lines, saving does not; once
    /// the calculation is exported, only the registration number of the DPS may be entered.
    pub VatCorrection = "vat.correction"
);
engine::typed_document!(VatCorrection => header = VatCorrectionHeader, tables = VatCorrectionTables);

/// What happens to the change of line 21 (розд. VI п. 5–6 Порядку № 21).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CarryMode {
    #[value(code = "NONE", label = "Рядок 21 не змінюється")]
    None,
    #[value(
        code = "CHAIN",
        label = "Ланцюжок: уточнюючі розрахунки за наступні періоди (розд. VI п. 6 Порядку № 21)"
    )]
    Chain,
    #[value(
        code = "ROUTED",
        label = "Різниця рядка 21 — у рядок 16.2 декларації місяця подання (розд. VI п. 5 Порядку № 21)"
    )]
    Routed,
}

/// The header of «Уточнюючий розрахунок з ПДВ». Semantic groups: the period and the registration
/// number are the calculation itself. The fields of the budget come first, because they are the
/// only ones the accountant enters; the fill command fills the rest.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct VatCorrectionHeader {
    #[field(
        label = "Період, що уточнюється",
        hint = "Місяць поданої декларації, у якій виправляється помилка (п. 50.1 ПКУ)"
    )]
    pub period: Option<Period>,
    #[field(
        label = "Сума за п. 200¹.3 ПКУ на момент подання",
        hint = "Якщо не заповнено — за даними СЕА ПДВ програми на дату розрахунку",
        facet = "Розрахунки з бюджетом"
    )]
    pub sea_amount: Option<Amount>,
    #[field(
        label = "Реєстраційний номер УР у ДПС (з квитанції)",
        plain,
        hint = "Вводиться після подання: потрапляє до таблиці «Дані уточнюючих розрахунків» декларації місяця подання"
    )]
    pub dps_reg_number: Option<i64>,
    #[field(
        label = "Рядок 18.2: зменшити залишок на суму",
        hint = "Типово — уся сума зменшення р. 18 у межах несплаченого залишку",
        facet = "Розрахунки з бюджетом"
    )]
    pub liability_reduction: Option<Amount>,
    #[field(flatten)]
    pub figures: CorrectionFigures,
}

/// The header fields that the fill command computes; they stay as they are once the calculation is
/// exported.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CorrectionFigures {
    #[field(
        label = "Що уточнюється",
        ctor = text,
        read_only,
        computed,
        hint = "Заповнюється кнопкою «Заповнити»: подана декларація (чи уточнюючий розрахунок), яку виправляють",
        facet = "Підстава",
        default
    )]
    pub basis: String,
    #[field(
        label = "Показники вже уточнювалися (рядок 031)",
        read_only,
        computed,
        hint = "Визначається кнопкою «Заповнити»: останнім за цей період подано уточнюючий розрахунок",
        facet = "Підстава"
    )]
    pub already_corrected: bool,
    #[field(
        label = "Різниця рядка 21",
        read_only,
        computed,
        hint = "Визначається кнопкою «Заповнити» за зміною рядка 21 і наступних декларацій",
        facet = "Сума"
    )]
    pub carry_mode: Option<CarryMode>,
    #[field(
        label = "До рядка 16.2 декларації місяця подання",
        read_only,
        hint = "Рахується кнопкою «Заповнити»: зміна рядка 21, якщо наступні декларації не зачеплено",
        facet = "Сума",
        default
    )]
    pub routed_amount: Amount,
    #[field(
        label = "Потрібні УР і за періоди",
        read_only,
        computed,
        hint = "Визначається кнопкою «Заповнити»: наступні періоди, у яких змінюються рядки 18 чи 20.2",
        facet = "Підстава",
        default
    )]
    pub affected_periods: String,
    #[field(
        label = "Недоплата",
        read_only,
        hint = "Рахується кнопкою «Заповнити»: збільшення податкових зобов'язань порівняно з поданою декларацією",
        facet = "Сума",
        default
    )]
    pub underpayment: Amount,
    #[field(
        label = "Переплата",
        read_only,
        hint = "Рахується кнопкою «Заповнити»: зменшення податкових зобов'язань порівняно з поданою декларацією",
        facet = "Сума",
        default
    )]
    pub overpayment: Amount,
    /// The rate of п. 50.1 ПКУ as a share of the underpayment (`0.03`).
    #[field(
        label = "Ставка штрафу",
        read_only,
        hint = "Визначається кнопкою «Заповнити»: ставка п. 50.1 ПКУ на дату розрахунку, нуль — якщо недоплати немає або діє звільнення",
        facet = "Штраф і пеня",
        default
    )]
    pub penalty_rate: Share,
    #[field(
        label = "Штраф (рядок 18.1)",
        read_only,
        hint = "Рахується кнопкою «Заповнити»: недоплата × ставка штрафу",
        facet = "Штраф і пеня",
        default
    )]
    pub penalty: Amount,
    #[field(
        label = "Підстава штрафу",
        ctor = text,
        read_only,
        computed,
        hint = "Заповнюється кнопкою «Заповнити»: чому штраф нараховано або не нараховано",
        facet = "Штраф і пеня",
        default
    )]
    pub penalty_note: String,
    #[field(
        label = "Прогноз пені (нараховує ДПС)",
        read_only,
        hint = "Рахується кнопкою «Заповнити»: орієнтовна пеня на недоплату і штраф до дати розрахунку",
        facet = "Штраф і пеня"
    )]
    pub interest_forecast: Option<Amount>,
    #[field(
        label = "Не сплачено до подання",
        read_only,
        hint = "Рахується кнопкою «Заповнити»: недоплата і штраф мінус вільний залишок сплаченого до бюджету",
        facet = "Штраф і пеня",
        default
    )]
    pub payment_shortfall: Amount,
    #[field(
        label = "Несплачений залишок ПЗ періоду (довідково, р. 18.2)",
        read_only,
        hint = "Рахується кнопкою «Заповнити»: зобов'язання періоду, не покриті сплатами (спершу найстаріші)",
        facet = "Розрахунки з бюджетом",
        default
    )]
    pub unpaid_liabilities: Amount,
    #[field(
        label = "Рядок 18.2",
        read_only,
        hint = "Рахується кнопкою «Заповнити»: зменшення рядка 18 у межах несплаченого залишку і суми, яку ви вказали",
        facet = "Розрахунки з бюджетом",
        default
    )]
    pub liability_reduction_applied: Amount,
    #[field(
        label = "Сума за п. 200¹.3 ПКУ (графа 3 р. 19.1)",
        read_only,
        hint = "Сума, яку ви вказали, або дані СЕА ПДВ програми на дату розрахунку",
        facet = "Розрахунки з бюджетом",
        default
    )]
    pub sea_amount_used: Amount,
}

/// A calculation line: columns 4, 5, 6 for both columns of the form.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CorrectionLine {
    #[field(label = "Код рядка", read_only)]
    pub code: Option<FormLine<VatReturn>>,
    #[field(label = "Рядок", read_only)]
    pub label: Option<String>,
    #[field(label = "Колонка А: було (графа 4)", read_only, default)]
    pub base_before: Amount,
    #[field(label = "Колонка А: стало (графа 5)", read_only, default)]
    pub base_after: Amount,
    #[field(label = "Колонка А: різниця (графа 6)", read_only, default)]
    pub base_diff: Amount,
    #[field(label = "Колонка Б: було (графа 4)", read_only, default)]
    pub vat_before: Amount,
    #[field(label = "Колонка Б: стало (графа 5)", read_only, default)]
    pub vat_after: Amount,
    #[field(label = "Колонка Б: різниця (графа 6)", read_only, default)]
    pub vat_diff: Amount,
}

/// A Д2 storno row kept in the calculation (columns 6, 8, 9, 10 of the Д2 table).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct D2StornoRow {
    #[field(label = "Місяць виникнення", ctor = int, read_only)]
    pub origin_month: Option<Month>,
    #[field(label = "Рік виникнення", ctor = int, read_only)]
    pub origin_year: Option<Year>,
    #[field(label = "ІПН постачальника", read_only)]
    pub ipn: Option<String>,
    #[field(label = "Місяць складання", ctor = int, read_only)]
    pub drawn_month: Option<Month>,
    #[field(label = "Рік складання", ctor = int, read_only)]
    pub drawn_year: Option<Year>,
    #[field(label = "Сума (графа 6)", read_only, default)]
    pub amount: Amount,
    #[field(label = "У погашення боргу (графа 8)", read_only, default)]
    pub debt_offset: Amount,
    #[field(label = "До відшкодування (графа 9)", read_only, default)]
    pub refund: Amount,
    #[field(label = "До ПК наступного періоду (графа 10)", read_only, default)]
    pub carry: Amount,
}

/// The tables of the calculation.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct VatCorrectionTables {
    #[table(label = "Рядки декларації")]
    pub lines: Vec<CorrectionLine>,
    #[table(
        label = "Д2: зміни від'ємного значення (сторно)",
        rename = "negativeValue"
    )]
    pub negative_value: Vec<D2StornoRow>,
}
