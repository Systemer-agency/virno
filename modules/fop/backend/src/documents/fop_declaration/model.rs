//! The single tax declaration as a structure: one header [`DeclarationHeader`] and one set of
//! tables [`DeclarationTables`] for both types, «Декларація платника єдиного податку — ФОП»
//! (F0103309 / F0103407) and the declaration of a 3rd group legal entity (J0103509). The form, the
//! labels of the payable rows and of the КВЕД table depend on the type ([`super::meta`]).

use engine::kinds::Kved;
use engine::prelude::*;
use engine::typed::{DocFields, DocTables, DocTotals, FieldEnum, Ref};

use crate::domain::decl_period::DeclPeriod;

engine::document_kind!(
    /// «Декларація платника єдиного податку — ФОП».
    pub FopDeclaration = "fop.declaration"
);
engine::document_kind!(
    /// «Декларація платника єдиного податку третьої групи (юридичної особи)».
    pub LegalDeclaration = "fop.single_tax_legal_declaration"
);
engine::typed_document!(FopDeclaration => header = DeclarationHeader, tables = DeclarationTables, totals = DeclarationTotals);
engine::typed_document!(LegalDeclaration => header = DeclarationHeader, tables = DeclarationTables, totals = DeclarationTotals);

/// The form of the declaration (наказ Мінфіну № 578 у ред. № 57).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeclForm {
    #[value(
        code = "F0103309",
        label = "F0103309 — квартальна (група 3, зміна групи)"
    )]
    F0103309,
    #[value(code = "F0103407", label = "F0103407 — річна (групи 1–2)")]
    F0103407,
    #[value(code = "J0103509", label = "J0103509 — декларація юридичної особи")]
    J0103509,
}

impl DeclForm {
    /// The forms of a type: J0103509 of a legal entity, F0103309 / F0103407 of a FOP.
    pub fn of(legal: bool) -> &'static [DeclForm] {
        if legal {
            &[DeclForm::J0103509]
        } else {
            &[DeclForm::F0103309, DeclForm::F0103407]
        }
    }
}

/// The type of the declaration (п. 50.1 ПКУ — уточнююча).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeclDocType {
    #[value(code = "REPORT", label = "Звітна")]
    Report,
    #[value(code = "REPORT_NEW", label = "Звітна нова")]
    ReportNew,
    #[value(code = "CLARIFYING", label = "Уточнююча")]
    Clarifying,
    #[value(code = "REFERENCE", label = "Довідково")]
    Reference,
}

/// The header of a declaration. Its semantic groups include the year, period, form and type, which
/// are the declaration itself. The order of the fields is that of the print form.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DeclarationHeader {
    #[field(label = "Рік", plain)]
    pub year: i64,
    #[field(label = "Звітний період", default_value(json!(DeclPeriod::Q1.code())))]
    pub period_type: DeclPeriod,
    /// The values are those of the type ([`DeclForm::of`]); see [`super::meta`].
    #[field(
        label = "Форма",
        read_only,
        computed,
        hint = "Визначається під час запису за групою єдиного податку і звітним періодом"
    )]
    pub form: Option<DeclForm>,
    #[field(label = "Тип декларації", default_value(json!(DeclDocType::Report.code())))]
    pub doc_type: DeclDocType,
    #[field(
        label = "8.1 Припинення діяльності (останній звітний період)",
        facet = "Податки"
    )]
    pub termination: bool,
    #[field(
        label = "8.2 Перехід на загальну систему оподаткування",
        facet = "Податки"
    )]
    pub to_general: bool,
    // The state, date and receipt of the filing are not fields of the document: the journal of
    // submissions is their only home (`regforms::filing`). The document shows them as
    // `extra.filing` and is marked filed by `regforms.filing.set {document}`.
    /// The label follows the form ([`super::meta`]).
    #[field(
        label = "До сплати (ряд. 14)",
        read_only,
        hint = "Рахується під час запису з книги обліку доходів, статусу платника і ставок року",
        facet = "Сума",
        default
    )]
    pub payable: Amount,
    /// The label follows the form ([`super::meta`]).
    #[field(
        label = "ВЗ до сплати (ряд. 25)",
        read_only,
        hint = "Рахується під час запису за даними обліку звітного періоду",
        facet = "Сума",
        default
    )]
    pub military_levy: Amount,
    #[field(
        label = "Подати до",
        read_only,
        computed,
        hint = "Граничний строк подання за звітним періодом; рахується під час запису",
        facet = "Строки"
    )]
    pub submit_by: Option<Date>,
    #[field(
        label = "Сплатити до",
        read_only,
        computed,
        hint = "Граничний строк сплати за звітним періодом; рахується під час запису",
        facet = "Строки"
    )]
    pub pay_by: Option<Date>,
    /// Why the rows could not be filled.
    #[field(
        label = "Чому не заповнено",
        ctor = text,
        read_only,
        computed,
        hint = "Заповнюється під час запису, якщо рядки декларації не вдалося заповнити за даними обліку",
        facet = "Сума"
    )]
    pub fill_problem: Option<String>,
}

/// A row of the declaration form, as the document keeps it.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DeclRowLine {
    /// The key of the line (`01`), the one in the data and the API; it is not shown, the accountant
    /// sees [`DeclRowLine::line_number`].
    #[field(label = "Код рядка", read_only, hidden)]
    pub code: Option<String>,
    /// The number of the line as printed on the form (on J0103509, «1» for the code `01`).
    #[field(label = "Рядок", read_only)]
    pub line_number: Option<String>,
    #[field(label = "Зміст", read_only)]
    pub label: Option<String>,
    #[field(label = "Сума, грн", read_only, default)]
    pub value: Amount,
}

/// A КВЕД of row 10 (J0103509: розд. I ряд. 4). The rows are filled from the КВЕД of the period's
/// income; the accountant adds a row by picking a КВЕД (an activity carried on without income yet)
/// or marks one «Не включати», and both survive «Заповнити за даними обліку».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DeclKvedLine {
    #[field(label = "Додати КВЕД", hint = "Діяльність велася, доходу ще немає")]
    pub kved: Option<Ref<Kved>>,
    #[field(label = "КВЕД", read_only)]
    pub code: Option<String>,
    #[field(label = "Назва", read_only)]
    pub name: Option<String>,
    #[field(label = "Основний", read_only)]
    pub main: bool,
    #[field(
        label = "Не включати",
        hint = "Діяльність не велася; лишається після перезаповнення"
    )]
    pub excluded: bool,
    #[field(label = "Додано вручну", read_only)]
    pub manual: bool,
}

/// A month of annex 1 (ЄСВ за себе).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct EsvAnnexLine {
    #[field(label = "Місяць", read_only)]
    pub month: Option<i64>,
    #[field(label = "Днів", read_only)]
    pub days: Option<i64>,
    #[field(label = "Сума нарахованого доходу (база), грн", read_only, default)]
    pub base: Amount,
    #[field(label = "Сума ЄСВ, грн", read_only, default)]
    pub esv: Amount,
}

/// The table parts of a declaration. The label of the КВЕД follows the form ([`super::meta`]).
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct DeclarationTables {
    #[table(label = "Рядки декларації")]
    pub rows: Vec<DeclRowLine>,
    #[table(label = "Види діяльності, за якими отримано дохід (ряд. 10)")]
    pub kveds: Vec<DeclKvedLine>,
    #[table(label = "Додаток 1: ЄСВ за себе")]
    pub esv_annex: Vec<EsvAnnexLine>,
}

/// The totals: the single tax payable (row 14 of F0103309 / F0103407, row 12 of J0103509), the main
/// total that the generic print form names.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct DeclarationTotals {
    #[field(label = "Єдиний податок до сплати", default)]
    pub total: Amount,
}
