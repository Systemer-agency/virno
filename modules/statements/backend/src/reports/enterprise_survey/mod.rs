//! `statements.enterprise_survey` — «№ 1-підприємництво (річна) «Структурне обстеження
//! підприємства»»: the form of the reporting year as a table of the codes of its rows and columns,
//! for manual transfer to «Кабінет респондента» or M.E.Doc. The values come from
//! [`crate::queries::survey::form`] (the same structure that the XML of the electronic form is
//! built from); this file only renders them. Printed by the generic print form of a report.

use chrono::NaiveDate;
use engine::core_catalogs::OrganizationData;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::report::{ColumnKey, params_object};
use engine::sections::Visibility;
use engine::typed::{FieldSet, Kind, Ref, ReportParams};

use crate::queries::survey::compute::Inputs;
use crate::queries::survey::form::{FormValues, Node, survey_values};

pub const CODE: &str = "statements.enterprise_survey";

/// The structural changes of the reporting year (ряд. 101–104).
const EVENTS: &[(&str, &str)] = &[
    (
        "101",
        "101 Зменшення активів унаслідок виділу частини майна для створення нового підприємства",
    ),
    (
        "102",
        "102 Зменшення активів унаслідок їх передавання, що призвело до зміни виду діяльності",
    ),
    (
        "103",
        "103 Збільшення активів унаслідок приєднання інших підприємств",
    ),
    (
        "104",
        "104 Збільшення активів унаслідок їх отримання, що призвело до появи нового виду діяльності",
    ),
];

/// «Інформація щодо відсутності даних».
const NO_DATA_REASONS: &[(&str, &str)] = &[
    (
        "TERMINATED",
        "Одиниця припинена або перебуває в стадії припинення",
    ),
    (
        "REORGANIZED",
        "Проведено чи проводиться реорганізація або передано виробничі фактори іншій одиниці",
    ),
];

/// The months of activity when none is given.
// not-a-norm: technical: a calendar constant, 12 months in a year
const FULL_YEAR_MONTHS: i64 = 12;

/// The parameters of `statements.enterprise_survey`: the organization, the reporting year and the answers
/// of the accountant (ряд. 100–104, 503, 507, 508, 602, «відсутність даних»).
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct SurveyParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "Звітний рік", meta = |f: FieldMeta| f.plain().required())]
    pub year: Option<i64>,
    #[field(flatten)]
    pub answers: SurveyAnswers,
}

/// The answers of the accountant (ряд. 100–104, 503, 507, 508, 602, «відсутність даних»): the
/// parameters of the report after the organization and the year, and of the XML S0400124.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct SurveyAnswers {
    #[field(
        label = "Місяців діяльності у звітному році (ряд. 100)",
        range(0, 12),
        default_value(json!(FULL_YEAR_MONTHS))
    )]
    pub activity_months: Option<i64>,
    #[field(
        label = "Структурна зміна у звітному році (ряд. 101–104)",
        ctor = enumeration(EVENTS)
    )]
    pub event: Option<String>,
    #[field(label = "Дата структурної зміни")]
    pub event_date: Option<NaiveDate>,
    #[field(
        label = "Неоплачувані власники та члени їхніх сімей, осіб (ряд. 602)",
        range(0, 100000)
    )]
    pub unpaid_owners: Option<i64>,
    #[field(
        label = "Навчальні відпустки, вихідна допомога, доплати при непрацездатності, грн (ряд. 503)",
        default
    )]
    pub line503: Amount,
    #[field(
        label = "Магазини роздрібної торгівлі, од. (ряд. 507)",
        range(0, 100000)
    )]
    pub shops: Option<i64>,
    #[field(label = "Торгова площа магазинів, м² (ряд. 508)", range(0, 100000000))]
    pub shop_area: Option<i64>,
    #[field(label = "Інформація щодо відсутності даних", ctor = enumeration(NO_DATA_REASONS))]
    pub no_data_reason: Option<String>,
}

impl SurveyParams {
    /// The reporting year (2000–2100).
    pub fn year(&self) -> Result<i32> {
        self.year
            // saturate: a year out of i32 is no year (refused right below)
            .and_then(|y| i32::try_from(y).ok())
            .filter(|y| (2000..=2100).contains(y))
            .ok_or_else(|| Error::field(Self::F.year.name(), "Вкажіть звітний рік"))
    }
}

impl SurveyAnswers {
    /// The answers of the accountant.
    pub fn inputs(&self) -> Result<Inputs> {
        let event = match (self.event.clone(), self.event_date) {
            (None, _) => None,
            (Some(e), Some(d)) => Some((e, d)),
            (Some(_), None) => {
                return Err(Error::field(
                    Self::F.event_date.name(),
                    "Вкажіть дату структурної зміни",
                ));
            }
        };
        Ok(Inputs {
            // saturate: the survey of a whole year by default (12 months)
            activity_months: self.activity_months.unwrap_or(FULL_YEAR_MONTHS),
            event,
            // saturate: a value not entered means no unpaid owners (a field of the survey)
            unpaid_owners: self.unpaid_owners.unwrap_or(0),
            // saturate: a value not entered means no shops (a field of the survey)
            shops: self.shops.unwrap_or(0),
            // saturate: a value not entered means none (a field of the survey)
            shop_area: self.shop_area.unwrap_or(0),
            // saturate: a value not entered means none (a field of the survey)
            no_data: self.no_data_reason.clone().unwrap_or_default(),
            line503: self.line503,
        })
    }
}

/// «Рядок».
const LINE: ColumnKey<String> = ColumnKey::flow("line");
/// «Графа».
const COLUMN: ColumnKey<String> = ColumnKey::flow("column");
/// «Показник».
const LABEL: ColumnKey<String> = ColumnKey::flow("label");
/// «Значення» (as the form shows it).
const VALUE: ColumnKey<String> = ColumnKey::flow("value");

pub struct EnterpriseSurvey;

impl Report for EnterpriseSurvey {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            CODE,
            "№ 1-підприємництво (річна): структурне обстеження підприємства",
        )
        .params(SurveyParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = SurveyParams::read(&params_object(params)?)?;
        let org = p.org.id();
        let year = p.year()?;
        let inputs = p.answers.inputs()?;
        let f = survey_values(ctx, &org, year, inputs)?;
        let card = ctx.catalog_item_of(Organization::CODE, &org)?;
        render(&f, &card)
    }
}

/// Reads the accountant's answers (ряд. 100–104, 503, 507, 508, 602, «відсутність даних») from the
/// report parameters; the XML of the electronic form S0400124 uses the same ones
/// (`crate::regforms::s0400124`).
pub fn inputs_of(params: &Value) -> Result<Inputs> {
    SurveyAnswers::read(&params_object(params)?)?.inputs()
}

/// Renders the report rows: a section is a group row, a line is a row with its code (and the value
/// of column 1), and the cells of a line are rows under it with the codes of the line and of the
/// column.
pub fn render(f: &FormValues, card: &engine::catalog::CatalogItem) -> Result<ReportResult> {
    let edrpou = card
        .data_draft::<OrganizationData>()
        .strict()?
        .edrpou
        // saturate: an organization without an ЄДРПОУ gets an empty cell
        .unwrap_or_default();
    let mut r = ReportResult::new(
        format!("{} {} за {} рік", f.number, f.title, f.year),
        format!(
            "{}, ЄДРПОУ {}. Бланк: {}. Термін подання — не пізніше {} (територіальному органу Держстату: «Кабінет респондента» або M.E.Doc)",
            card.name,
            edrpou,
            f.order.replacen("Наказ", "наказ", 1),
            f.deadline.format("%d.%m.%Y")
        ),
        vec![
            LINE.column("Рядок"),
            COLUMN.column("Графа"),
            LABEL.column("Показник"),
            VALUE.column("Значення"),
        ],
    );
    r.rows = f.sections.iter().map(|n| row(n, 0)).collect();
    if !f.checks.is_empty() {
        let mut c = ReportRow::new(0).style(RowStyle::Group).put(
            &LABEL,
            &"Контролі бланка і Роз'яснень Держстату".to_string(),
        );
        for m in &f.checks {
            c = c.child(ReportRow::new(1).put(&LABEL, m));
        }
        r.rows.push(c);
    }
    r.notices(f.notices.iter().cloned());
    Ok(r)
}

fn row(n: &Node, level: u32) -> ReportRow {
    let mut r = ReportRow::new(level);
    if n.group {
        r = r.style(RowStyle::Group);
    }
    r = r
        .put_opt(&LINE, n.line.as_ref())
        .put_opt(&COLUMN, n.column.as_ref())
        .put(&LABEL, &n.label)
        .put_opt(&VALUE, n.value.as_ref().map(|v| v.text()).as_ref());
    for c in &n.children {
        r = r.child(row(c, level + 1));
    }
    r
}

/// Where the report appears in the menu, in order. Registered with the report as `Menu::place`: the
/// metadata do not place the type.
pub(crate) fn placements() -> [Placement; 1] {
    [Placement::new("reporting", "regulatory", 70)
        .label("1-підприємництво (річна, Держстат)")
        .visible(Visibility::legal_entity())]
}
