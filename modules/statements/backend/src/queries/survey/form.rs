//! The values of form № 1-підприємництво (річна) by the codes of its rows and columns: the single
//! structure that the report `statements.enterprise_survey` (`crate::reports::enterprise_survey`)
//! and the XML of the electronic form are built from. [`survey_values`] gives the sections of the
//! reporting year's edition with every line and every cell in the unit of the form, the controls of
//! the form and the notices. Nothing about rendering is decided here.
//!
//! Rounding (Роз'яснення, розд. I п. 2–5; Інструкція № 286 п. 1.9): values are in thousands of
//! hryvnias with one decimal (sections 3, 4, 5, 7) or in whole thousands (sections 8, 9), persons
//! and hours in whole numbers. Money is presented by algorithm R of the kernel
//! ([`super::rounding`]): a total of a form control is its own exact value rounded, and its lines
//! absorb the difference, one unit per line, so the controls «ряд. 300 = сума рядків», «ряд. 400 =
//! ряд. 300 гр. 6», «1000 = 1100 + 1300», «гр. 11 = гр. 1 + 2 + 3 − 5 + 10» hold in the presented
//! numbers.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::core_catalogs::OrganizationData;
use engine::format::money;
use engine::kinds::Organization;
use engine::notice::Notice;
use engine::ports::WorkerKind;
use engine::prelude::*;
use engine::typed::{Kind, TypedRow};
use kernel::Exact;
use serde::Serialize;

use super::compute::{Activity, AssetMoves, Inputs, Survey, compute, ordered_kveds};
use super::nace;
use super::rounding;
use crate::rules::notices::survey::SurveyNotice;

/// A cell value in the unit of the form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Value {
    /// A whole number: persons, hours, months, whole thousands of hryvnias (sections 8, 9), m².
    Int(i64),
    /// Thousands of hryvnias with one decimal, in tenths (`17310` is 1 731,0).
    Tenths(i64),
    /// A text: a code (КВЕД, NACE), a name, a date «число.місяць».
    Text(String),
    /// A «V» mark of the form (set or empty).
    Mark(bool),
    /// «Так» / «Ні».
    YesNo(bool),
}

impl Value {
    /// The value as the form prints it: «1 731,0», «15 320», «V», «Так».
    pub fn text(&self) -> String {
        match self {
            Value::Int(v) => fmt0(*v),
            Value::Tenths(v) => fmt1(*v),
            Value::Text(t) => t.clone(),
            Value::Mark(on) => {
                if *on {
                    "V".into()
                } else {
                    String::new()
                }
            }
            Value::YesNo(b) => {
                if *b {
                    "Так".into()
                } else {
                    "Ні".into()
                }
            }
        }
    }
}

/// A node of the form: a section (`group`), a line (`line` with its column 1 value or its cells as
/// children), a cell (`line` and `column`) or a text without a code.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    pub line: Option<String>,
    pub column: Option<String>,
    pub label: String,
    pub value: Option<Value>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub group: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Node>,
}

impl Node {
    pub fn child(mut self, n: Node) -> Self {
        self.children.push(n);
        self
    }

    fn walk<'a>(&'a self, out: &mut Vec<&'a Node>) {
        out.push(self);
        for c in &self.children {
            c.walk(out);
        }
    }
}

/// The form for a year: the edition, the deadline, the sections with their values, and the
/// controls.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormValues {
    pub year: i32,
    /// The code of the edition (`96`, `202`) and its order.
    pub edition: String,
    pub order: String,
    pub deadline: NaiveDate,
    pub title: String,
    pub number: String,
    pub sections: Vec<Node>,
    /// The controls of the form and of the Роз'яснення that do not hold.
    pub checks: Vec<String>,
    /// Remarks on the figures ([`SurveyNotice::Remark`]): the report shows them above its table,
    /// and the S0400124 package as its remarks.
    #[serde(skip)]
    pub notices: Vec<Notice>,
}

impl FormValues {
    /// Every node of the form, depth first.
    pub fn nodes(&self) -> Vec<&Node> {
        let mut out = Vec::new();
        for s in &self.sections {
            s.walk(&mut out);
        }
        out
    }

    /// The value of the cell `line` × `column` (column `1` for a line with one value). The first
    /// match is returned, because a КВЕД class is a line both of section III and of section XI.
    pub fn value(&self, line: &str, column: &str) -> Option<&Value> {
        self.nodes()
            .into_iter()
            .find(|n| n.line.as_deref() == Some(line) && n.column.as_deref() == Some(column))
            .and_then(|n| n.value.as_ref())
    }
}

/// The form of `org` for `year` with the values the accountant entered.
pub fn survey_values(ctx: &ReadCtx<'_>, org: &Id, year: i32, inputs: Inputs) -> Result<FormValues> {
    let s = compute(ctx, org, year, inputs)?;
    let card = ctx.catalog_item_of(Organization::CODE, org)?;
    let cal = engine::calendar::NormCalendar::load(ctx)?;
    let table = nace::NaceTable::load(ctx)?;
    form_values(&cal, &s, &card, &table)
}

/// The columns of section 3: `(column, label, Eurostat code)`.
const S3_COLUMNS: &[(&str, &str, &str)] = &[
    (
        "1",
        "Середня кількість працівників (середньооблікова кількість штатних працівників, середня кількість зовнішніх сумісників та працюючих за цивільно-правовими договорами), осіб",
        "220102",
    ),
    (
        "2",
        "Дохід від реалізації продукції (товарів, робіт, послуг) без ПДВ та акцизного податку",
        "250101",
    ),
    (
        "3",
        "Вартість продукції (робіт, послуг) власного виробництва для внутрішніх потреб підприємства (рахунки 15, 23)",
        "",
    ),
    (
        "4",
        "Вартість продукції власного виробництва для внутрішніх потреб підприємства з метою інвестування свого підприємства (рахунок 15)",
        "",
    ),
    (
        "5",
        "Капітальні інвестиції в матеріальні активи (без ПДВ) (рахунок 15, субрахунки 151, 152, 153, 155)",
        "260101",
    ),
    (
        "6",
        "Матеріальні витрати та витрати на оплату послуг, використані у виробництві продукції (товарів, послуг) (без ПДВ) (рахунки 23, 91, 92, 93, 94)",
        "",
    ),
    (
        "7",
        "Із гр.6 – платежі підрядникам (із рахунку 63 або із рахунку 68)",
        "240106",
    ),
    ("8", "Амортизація (рахунки 23, 83, 91, 92, 93)", ""),
    (
        "9",
        "Витрати на оплату праці (рахунки 47, 66, 81)",
        "220302",
    ),
    (
        "10",
        "Відрахування на соціальні заходи (рахунки 65, 82)",
        "220303",
    ),
    (
        "11",
        "Запаси незавершеного виробництва (рахунки 23, 25) на початок року",
        "240202",
    ),
    (
        "12",
        "Запаси незавершеного виробництва (рахунки 23, 25) на кінець року",
        "240202",
    ),
    (
        "13",
        "Запаси готової продукції (рахунки 26, 27) на початок року",
        "240202",
    ),
    (
        "14",
        "Запаси готової продукції (рахунки 26, 27) на кінець року",
        "240202",
    ),
    (
        "15",
        "Запаси товарів для перепродажу (без ПДВ) (рахунок 28) на початок року",
        "240203",
    ),
    (
        "16",
        "Запаси товарів для перепродажу (без ПДВ) (рахунок 28) на кінець року",
        "240203",
    ),
    (
        "17",
        "Вартість товарів та послуг, придбаних у звітному році для перепродажу (без ПДВ) (рахунок 28)",
        "240102",
    ),
];

/// The section 4 line for costs without an ОНП-2020 code (not a row of the form).
const UNCLASSIFIED: &str = "-";

/// The rows of section 8 with their labels.
const S8_ROWS: &[(&str, &str)] = &[
    (
        "1000",
        "Усього вартість необоротних активів (сума ряд. 1100, 1300)",
    ),
    ("1100", "Матеріальні активи (сума ряд. 1110–1200)"),
    ("1110", "житлові будинки"),
    ("1120", "нежитлові будівлі"),
    ("1130", "інженерні споруди"),
    ("1140", "машини, обладнання та інвентар"),
    ("1150", "транспортні засоби"),
    ("1160", "земельні ділянки"),
    ("1161", "капітальні витрати на поліпшення земель"),
    ("1170", "довгострокові біологічні активи рослинництва"),
    ("1180", "довгострокові біологічні активи тваринництва"),
    ("1190", "інші матеріальні активи"),
    ("1200", "інвестиційна нерухомість"),
    ("1300", "Нематеріальні активи"),
    ("1400", "Незавершені капітальні інвестиції"),
    ("1500", "Необоротні активи, утримувані для продажу"),
];

/// The rows of section 9.1.
const S9_ROWS: &[(&str, &str)] = &[
    ("2000", "Усього капітальних інвестицій (рахунок 15)"),
    ("2100", "Матеріальні активи"),
    ("2110", "житлові будинки"),
    ("2111", "із ряд. 2110 – житло для продажу (із рахунку 23)"),
    ("2120", "нежитлові будівлі"),
    ("2130", "інженерні споруди"),
    ("2140", "машини, обладнання та інвентар"),
    ("2141", "із ряд. 2140 – комп'ютерна техніка"),
    (
        "2142",
        "із ряд. 2140 – інше електричне й електронне устатковання",
    ),
    ("2143", "із ряд. 2140 – меблі та приладдя"),
    ("2144", "із ряд. 2140 – комунікаційне обладнання"),
    ("2150", "транспортні засоби"),
    ("2151", "із ряд. 2150 – автотранспортні засоби"),
    ("2160", "земельні ділянки"),
    ("2161", "капітальні витрати на поліпшення земель"),
    ("2170", "довгострокові біологічні активи рослинництва"),
    ("2180", "довгострокові біологічні активи тваринництва"),
    ("2190", "інші матеріальні активи"),
    (
        "2201",
        "вартість обладнання, що забезпечує функціонування будівель та інженерних споруд",
    ),
    ("2300", "Нематеріальні активи"),
    ("2310", "права користування природними ресурсами та майном"),
    (
        "2311",
        "із ряд. 2310 – права користування земельною ділянкою",
    ),
    (
        "2315",
        "права на комерційні позначення, об'єкти промислової власності",
    ),
    ("2321", "програмне забезпечення"),
    ("2322", "активи з розвідки"),
    (
        "2323",
        "авторське право і суміжні з ним права (крім програмного забезпечення і баз даних)",
    ),
    ("2324", "бази даних"),
    (
        "2501",
        "витрати на оплату послуг юристів, оцінювачів, агентів із нерухомості, пов'язані з переходом прав власності",
    ),
];

/// The rows of section 9.2 and the rows of 9.1 they belong to.
const S92_ROWS: &[(&str, &str, &[&str])] = &[
    ("5000", "Усього", &["2000"]),
    ("5110", "житлові будинки", &["2110"]),
    ("5120", "нежитлові будівлі", &["2120"]),
    ("5130", "інженерні споруди", &["2130"]),
    ("5140", "машини, обладнання та інвентар", &["2140"]),
    ("5150", "транспортні засоби", &["2150"]),
    (
        "5321",
        "програмне забезпечення та бази даних",
        &["2321", "2324"],
    ),
];

/// Thousands of hryvnias with one decimal, in units of 0.1 thousand (100 UAH), for a line outside
/// every control of the form: `R(exact)` of the kernel ([`rounding::own`]).
fn units1(a: Amount) -> i64 {
    rounding::own(a, rounding::TENTHS)
}

/// Whole thousands of hryvnias for a line outside every control of the form.
fn units0(a: Amount) -> i64 {
    rounding::own(a, rounding::WHOLE)
}

/// A total and its lines in units of `step`: the total a key line, its difference one unit to a
/// line (algorithm R, [`rounding::total_of`]).
fn total_and_lines(total: &str, lines: &[(String, Amount)], step: u32) -> (i64, Vec<i64>) {
    let r = rounding::total_of(total, lines, step);
    (r.get(total), lines.iter().map(|(l, _)| r.get(l)).collect())
}

/// Splits a total headcount into whole numbers by the shares (largest remainder).
fn apportion_int(total: i64, shares: &[Exact]) -> Vec<i64> {
    let sum: Exact = shares.iter().copied().sum();
    if sum.is_zero() || total == 0 {
        return vec![0; shares.len()];
    }
    let exact: Vec<Decimal> = shares
        .iter()
        .map(|s| {
            (Exact::new(total.into()) * *s)
                .checked_div(sum)
                // saturate: with a zero total of the shares there is nothing to distribute, and
                // every part is zero
                .unwrap_or(Exact::ZERO)
                .decimal()
        })
        .collect();
    let mut out: Vec<i64> = exact
        .iter()
        // saturate: the floor of a part of a whole-number total fits i64
        .map(|d| d.floor().try_into().unwrap_or(0))
        .collect();
    let mut left = total - out.iter().sum::<i64>();
    let mut order: Vec<usize> = (0..out.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(exact[i] - exact[i].floor()));
    for i in order {
        if left <= 0 {
            break;
        }
        out[i] += 1;
        left -= 1;
    }
    out
}

/// «1 731,0» from units of 0.1.
fn fmt1(units: i64) -> String {
    let sign = if units < 0 { "-" } else { "" };
    let u = units.unsigned_abs();
    format!("{sign}{},{}", group(u / 10), u % 10)
}

/// «1 731»: whole numbers with grouped thousands.
fn fmt0(v: i64) -> String {
    let sign = if v < 0 { "-" } else { "" };
    format!("{sign}{}", group(v.unsigned_abs()))
}

fn group(v: u64) -> String {
    let s = v.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// A row of a section: `line`, `label` and, when `value` is set, the value of column 1.
fn line(code: &str, label: impl Into<String>, value: Option<Value>) -> Node {
    Node {
        line: Some(code.to_string()),
        column: value.as_ref().map(|_| "1".to_string()),
        label: label.into(),
        value,
        ..Default::default()
    }
}

/// A cell of a row with several columns.
fn cell(code: &str, column: &str, label: &str, value: Value) -> Node {
    Node {
        line: Some(code.to_string()),
        column: Some(column.to_string()),
        label: label.to_string(),
        value: Some(value),
        ..Default::default()
    }
}

fn section(label: String) -> Node {
    Node {
        label,
        group: true,
        ..Default::default()
    }
}

/// A row of the header without a code.
fn info(label: &str, value: String) -> Node {
    Node {
        label: label.to_string(),
        value: Some(Value::Text(value)),
        ..Default::default()
    }
}

/// A text row without a code and a value.
fn note(label: impl Into<String>) -> Node {
    Node {
        label: label.into(),
        ..Default::default()
    }
}
/// Builds the values of the form from the exact values.
pub fn form_values(
    cal: &engine::calendar::NormCalendar,
    s: &Survey,
    card: &engine::catalog::CatalogItem,
    nace_table: &nace::NaceTable,
) -> engine::Result<FormValues> {
    let ed = &s.edition;
    let mut f = FormValues {
        year: s.year.get(),
        edition: ed.code.clone(),
        order: ed.order.clone(),
        deadline: s.deadline,
        title: s.title.clone(),
        number: s.number.clone(),
        sections: Vec::new(),
        checks: Vec::new(),
        notices: Vec::new(),
    };
    let mut checks: Vec<String> = Vec::new();
    // The header of the form.
    let mut head = section("Ідентифікаційні дані респондента".into());
    // The fields of the organization card are read by their identifiers: a damaged value is an
    // error of that card field, named by its label.
    let (d, o) = (&card.data, OrganizationData::F);
    let full_name = d.read_or_default(o.full_name)?;
    for (label, v) in [
        ("Ідентифікаційний код ЄДРПОУ", d.read_or_default(o.edrpou)?),
        (
            "Найменування",
            if full_name.is_empty() {
                card.name.clone()
            } else {
                full_name
            },
        ),
        (
            "Місцезнаходження",
            d.read(o.address)?
                .map_or_else(String::new, |a| a.presentation()),
        ),
        ("Код території за КАТОТТГ", d.text_at(o.katottg)?),
    ] {
        head = head.child(info(label, v));
    }
    if !s.inputs.no_data.is_empty() {
        let reason = match s.inputs.no_data.as_str() {
            "TERMINATED" => "Одиниця припинена або перебуває в стадії припинення",
            _ => {
                "Проведено чи проводиться реорганізація або передано виробничі фактори іншій одиниці"
            }
        };
        head = head.child(info(
            "Інформація щодо відсутності даних",
            format!("V {reason}"),
        ));
    }
    f.sections.push(head);

    // section 1
    let mut s1 = section(format!(
        "{}. Структурні зміни та інші події, що відбулися на підприємстві у звітному році",
        ed.section_number(1)
    ));
    s1 = s1.child(line(
        "100",
        "Господарська діяльність здійснювалась протягом … місяців звітного року",
        Some(Value::Int(s.inputs.activity_months)),
    ));
    let event_lines = [
        (
            "101",
            "Зменшення активів унаслідок виділу частини майна для створення нового підприємства-юридичної особи",
        ),
        (
            "102",
            "Зменшення активів унаслідок їх передавання (відчуження, продажу), що призвело до зміни/зникнення одного з видів економічної діяльності підприємства",
        ),
        (
            "103",
            "Збільшення активів унаслідок приєднання інших підприємств-юридичних осіб, які припинили свою діяльність",
        ),
        (
            "104",
            "Збільшення активів унаслідок їх отримання (купівлі), що призвело до появи нового виду економічної діяльності підприємства",
        ),
    ];
    for (code, label) in event_lines {
        let date = s
            .inputs
            .event
            .as_ref()
            .filter(|(e, _)| e == code)
            .map(|(_, d)| d.format("%d.%m").to_string());
        s1 = s1.child(line(
            code,
            label,
            // saturate: without a date on the card, the survey cell is empty
            Some(Value::Text(date.unwrap_or_default())),
        ));
    }
    s1 = s1
        .child(line(
            "105",
            "Узято в оренду основні засоби іншого підприємства",
            Some(Value::Mark(s.leases.leased_in)),
        ))
        .child(line(
            "106",
            "Передано в оренду основні засоби свого підприємства",
            Some(Value::Mark(s.leases.leased_out)),
        ));
    let none = s.inputs.event.is_none() && !s.leases.leased_in && !s.leases.leased_out;
    s1 = s1.child(line(
        "107",
        "На підприємстві не було жодної з вищенаведених подій",
        Some(Value::Mark(none)),
    ));
    f.sections.push(s1);

    // section 2
    f.sections.push(
        section(format!(
            "{}. Інформація щодо зовнішньоекономічної діяльності у звітному році",
            ed.section_number(2)
        ))
        .child(line(
            "200",
            "Чи здійснювало Ваше підприємство експорт-імпорт продукції (товарів, послуг) протягом звітного року?",
            Some(Value::YesNo(s.abroad.trade)),
        ))
        .child(line(
            "201",
            "Чи здійснювало Ваше підприємство експорт-імпорт послуг протягом звітного року?",
            Some(Value::YesNo(s.abroad.services)),
        )),
    );

    // section 3
    let kveds = ordered_kveds(s);
    let empty = Activity::default();
    let acts: Vec<&Activity> = kveds
        .iter()
        // saturate: a КВЕД with no figures in the year is an activity of zeros
        .map(|k| s.activities.get(k).unwrap_or(&empty))
        .collect();
    // гр. 1: the annual average of each kind of workers spread over the classes
    let mut persons = vec![0i64; kveds.len()];
    for (kind, avg) in &s.workers.average {
        let shares: Vec<Exact> = acts
            .iter()
            // saturate: an activity without worker-days of the kind gets zero
            .map(|a| a.worker_days.get(kind).copied().unwrap_or_default())
            .collect();
        for (i, v) in apportion_int(*avg, &shares).into_iter().enumerate() {
            persons[i] += v;
        }
    }
    let total_persons: i64 = s.workers.average.values().sum();
    let pick: [fn(&Activity) -> Amount; 9] = [
        |a| a.revenue,
        |a| a.own_use,
        |a| a.own_invest,
        |a| a.capex,
        |a| a.materials,
        |a| a.subcontract,
        |a| a.depreciation,
        |a| a.labor,
        |a| a.social,
    ];
    // Columns 2–10 by class and their totals.
    let mut by_col: Vec<(i64, Vec<i64>)> = Vec::new();
    for f in pick {
        // «Усього по підприємству (рядок 300) (сума рядків за видами економічної діяльності)»
        let parts: Vec<(String, Amount)> = kveds
            .iter()
            .zip(&acts)
            .map(|(k, a)| (k.clone(), f(a)))
            .collect();
        by_col.push(total_and_lines("300", &parts, rounding::TENTHS));
    }
    let stocks = [
        s.wip.0,
        s.wip.1,
        s.finished.0,
        s.finished.1,
        s.goods.0,
        s.goods.1,
        s.goods_bought,
    ];
    let mut s3 = section(format!(
        "{}. Розподіл основних показників за видами економічної діяльності (тис. грн з одним десятковим знаком; графа 1 — осіб)",
        ed.section_number(3)
    ));
    let mut total_row = line("300", "Усього по підприємству", None);
    for (col, label, _) in S3_COLUMNS {
        // saturate: the codes of S3_COLUMNS are numbers (constants of the form)
        let n: usize = col.parse().unwrap_or(0);
        let v = match n {
            1 => Value::Int(total_persons),
            2..=10 => Value::Tenths(by_col[n - 2].0),
            _ => Value::Tenths(units1(stocks[n - 11])),
        };
        total_row = total_row.child(cell("300", col, label, v));
    }
    s3 = s3.child(total_row);
    for (i, k) in kveds.iter().enumerate() {
        let name = if acts[i].name.is_empty() && k == &s.main_kved.0 {
            s.main_kved.1.clone()
        } else {
            acts[i].name.clone()
        };
        let mut row = line(k, name, None);
        for (col, label, _) in S3_COLUMNS {
            // saturate: the codes of S3_COLUMNS are numbers (constants of the form)
            let n: usize = col.parse().unwrap_or(0);
            let v = match n {
                1 => Value::Int(persons[i]),
                2..=10 => Value::Tenths(by_col[n - 2].1[i]),
                // The stocks are of the enterprise: the main class.
                _ if k == &s.main_kved.0 => Value::Tenths(units1(stocks[n - 11])),
                _ => Value::Tenths(0),
            };
            row = row.child(cell(k, col, label, v));
        }
        s3 = s3.child(row);
        if by_col[0].1[i] > 0 && persons[i] == 0 && s.inputs.unpaid_owners == 0 {
            checks.push(format!(
                "Вид діяльності {k}: є дохід (графа 2), але немає працівників (графа 1) — вкажіть КВЕД у картках працівників, що працюють у цьому виді діяльності (Роз'яснення, розд. IV.3)"
            ));
        }
    }
    f.sections.push(s3);
    let (g6, g7, g9, g10) = (by_col[4].0, by_col[5].0, by_col[7].0, by_col[8].0);
    if g7 > 0 && g7 >= g6 {
        checks.push("Графа 7 розділу 3 має бути менша за графу 6".into());
    }
    if g10 > 0 && g10 >= g9 {
        checks.push("Графа 10 розділу 3 має бути менша за графу 9".into());
    }
    if (total_persons > 0) != (g9 > 0) {
        checks.push("Графа 1 і графа 9 розділу 3 заповнюються разом: є працівники — є витрати на оплату праці і навпаки (Роз'яснення, розд. IV.2)".into());
    }

    // Section 4 «ряд. 400 … (сума рядків 401÷488 гр.1)» with the costs not classified by ОНП-2020.
    let mut parts: Vec<(String, Amount)> = ed
        .products
        .iter()
        .map(|p| {
            // saturate: a product line with no sales in the year is zero
            let v = s.products.get(&p.line).copied().unwrap_or(Amount::ZERO);
            (p.line.clone(), v)
        })
        .collect();
    let unclassified: Amount = s.unclassified.values().fold(Amount::ZERO, |x, y| x + *y);
    parts.push((UNCLASSIFIED.to_string(), unclassified));
    let (total4, rows4) = total_and_lines("400", &parts, rounding::TENTHS);
    let mut s4 = section(format!(
        "{}. Розподіл матеріальних витрат і витрат на оплату послуг, використаних у виробництві продукції (товарів, послуг), за видами продукції (уключаючи послуги) (тис. грн з одним десятковим знаком)",
        ed.section_number(4)
    ));
    s4 = s4.child(line(
        "400",
        "Усього по підприємству (ряд. 400 = ряд. 300 гр. 6 розділу 3)",
        Some(Value::Tenths(total4)),
    ));
    let mut kinds_used = 0;
    for (i, p) in ed.products.iter().enumerate() {
        if rows4[i] != 0 {
            kinds_used += 1;
            s4 = s4.child(line(
                &p.line,
                format!("{} {}", p.onp_text, p.label),
                Some(Value::Tenths(rows4[i])),
            ));
        }
    }
    // saturate: without rows in section 4, the last row number is zero
    let last = rows4.last().copied().unwrap_or(0);
    if !unclassified.is_zero() {
        s4 = s4.child(line(
            "",
            "Не розподілено за видами продукції: вкажіть код ОНП у статтях витрат або номенклатурі",
            Some(Value::Tenths(last)),
        ));
        let names: Vec<String> = s.unclassified.keys().cloned().collect();
        checks.push(format!(
            "Розділ 4: витрати {} грн не мають коду ОНП-2020 — вкажіть «Вид продукції за ОНП-2020» у статтях витрат: {}",
            engine::format::money(unclassified),
            names.join("; ")
        ));
    }
    let lease = Value::Tenths(units1(s.lease));
    let agency = Value::Tenths(units1(s.agency));
    let per_diem = Value::Tenths(units1(s.per_diem));
    s4 = s4
        .child(line(
            &ed.lease_line,
            format!(
                "Із рядків {} гр. 1 розділу 4: витрати з оперативної оренди (лізингу) зі строком більше одного року",
                ed.lease_of.join(", ")
            ),
            Some(lease),
        ))
        .child(line(
            &ed.agency_line,
            format!(
                "Із рядка {} гр. 1 розділу 4: платежі агентствам з працевлаштування за послуги з підбору працівників",
                ed.agency_of.join(", ")
            ),
            Some(agency),
        ))
        .child(line(
            &ed.per_diem_line,
            "Добові витрати (рахунок 37, субрахунок 372)",
            Some(per_diem),
        ));
    f.sections.push(s4);
    if total4 > 0 && kinds_used < 2 {
        checks.push("Розділ 4: якщо графа 6 розділу 3 заповнена, наводиться не менше двох видів продукції (Роз'яснення, розд. V.2)".into());
    }

    // section 5
    let energy = units1(s.energy);
    let s5 = section(format!(
        "{}. Інші показники (тис. грн з одним десятковим знаком, крім ряд. 507, 508)",
        ed.section_number(5)
    ))
    .child(line("500", "Дохід від продажу основних засобів (без ПДВ), утримуваних для продажу (рахунок 71, субрахунок 712)", Some(Value::Tenths(units1(s.asset_sale)))))
    .child(line("501", "Дохід від виконання будівельних робіт на умовах підряду (без ПДВ) (рахунок 70)", Some(Value::Tenths(units1(s.construction)))))
    .child(line("502", "Субсидії та дотації на виробництво (рахунки 48, 71)", Some(Value::Tenths(units1(s.subsidies)))))
    .child(line("503", "Витрати на навчальні відпустки, у зв'язку з реорганізацією та скороченням штату, доплати в разі тимчасової непрацездатності (рахунки 47, 66, 81)", Some(Value::Tenths(units1(s.inputs.line503)))))
    .child(line("504", "Витрати на придбання енергопродуктів для власних потреб (крім використаних як сировина та для перепродажу) (без ПДВ) (із рахунку 63 або 68)", Some(Value::Tenths(energy))))
    .child(line("505", "Податки та збори, пов'язані з виробництвом продукції (товарів, послуг) (із рахунку 64)", Some(Value::Tenths(units1(s.taxes)))))
    .child(line("506", "Податки та збори, пов'язані з обсягом реалізованої продукції (товарів, послуг), крім ПДВ та акцизного податку (із рахунку 64)", Some(Value::Tenths(0))))
    .child(line("507", "Кількість магазинів роздрібної торгівлі, од", Some(Value::Int(s.inputs.shops))))
    .child(line("508", "Торгова площа магазинів роздрібної торгівлі, м2", Some(Value::Int(s.inputs.shop_area))));
    f.sections.push(s5);
    if energy > 0 && energy >= g6 {
        checks.push("Рядок 504 має бути менший за графу 6 розділу 3".into());
    }
    let l503 = units1(s.inputs.line503);
    if l503 > 0 && l503 >= g9 {
        checks.push("Рядок 503 має бути менший за графу 9 розділу 3".into());
    }

    // section 6
    let fte: i64 = s.workers.fte.values().sum();
    let hours = crate::queries::survey::workers::even(s.workers.hours);
    f.sections.push(
        section(format!(
            "{}. Кількість працівників та відпрацьований час (у цілих числах)",
            ed.section_number(6)
        ))
        .child(line("600", "Середня кількість працівників в еквіваленті повної зайнятості, осіб", Some(Value::Int(fte))))
        .child(line("601", "Кількість відпрацьованих годин працівниками, указаними в рядку 300 гр. 1 розділу 3, людиногодин", Some(Value::Int(hours))))
        .child(line("602", "Кількість неоплачуваних власників, засновників підприємства та членів їхніх сімей, осіб", Some(Value::Int(s.inputs.unpaid_owners)))),
    );
    let norm = i64::from(cal.working_days_between(s.year.first_day(), s.year.last_day())) * 8;
    if total_persons > 0 && hours > total_persons * norm {
        checks.push(format!(
            "Рядок 601 / графа 1 розділу 3 = {} год більше за норму робочого часу року {} год: середня кількість кожного виду працівників округлюється окремо (тимчасове рішення, правило уточнюється)",
            fmt0(hours / total_persons),
            fmt0(norm)
        ));
    }
    if (total_persons > 0) != (fte > 0) {
        checks.push(
            "Графа 1 розділу 3 і рядок 600 заповнюються разом (Роз'яснення, розд. VII.1)".into(),
        );
    }
    // saturate: without workers of the kind, the average is zero
    let kinds = |k: WorkerKind| s.workers.average.get(&k).copied().unwrap_or(0);
    // The worker kinds explain a figure: without workers, графа 1 is zero and there is nothing to
    // explain (the payroll module reads no worker of the year).
    if s.workers.available && total_persons > 0 {
        f.notices.push(Notice::new(SurveyNotice::Remark, format!(
            "Графа 1 розділу 3: штатні — {}, зовнішні сумісники — {}, за цивільно-правовими договорами (з гіг-спеціалістами) — {}; кожен вид — сума місячних середніх / 12 з округленням за правилом парної цифри",
            kinds(WorkerKind::Staff),
            kinds(WorkerKind::ExternalCombined),
            kinds(WorkerKind::CivilContract)
        )));
    }

    // section 7
    f.sections.push(
        section(format!("{}. Виробничі запаси (тис. грн з одним десятковим знаком)", ed.section_number(7)))
            .child(
                line("700", "Виробничі запаси (сировина, основні й допоміжні матеріали, комплектуючі вироби та інші матеріальні цінності, уключаючи малоцінні та швидкозношувані предмети) без ПДВ (рахунки 20, 22)", None)
                    .child(cell("700", "1", "На початок року", Value::Tenths(units1(s.materials_stock.0))))
                    .child(cell("700", "2", "На кінець року", Value::Tenths(units1(s.materials_stock.1)))),
            ),
    );

    // section 8
    f.sections.push(assets_section(s, &mut checks));

    // section 9
    f.sections.push(capex_section(s, &mut checks));

    // section 10
    f.sections.push(
        section(format!("{}. Основні показники по місцевих одиницях", ed.section_number(10))).child(
            note("Заповнюється, якщо підприємство має 2 і більше місцевих одиниць (філія, офіс, склад, магазин у різних місцях); програма не веде місцевих одиниць — для одного місця діяльності розділ не заповнюється",
            ),
        ),
    );

    // section XI (№ 202)
    if ed.recoding {
        let table = match &nace_table.edition {
            Some(date) => format!("таблиця відповідності Держстату від {date}"),
            None => nace::NOT_LOADED.to_string(),
        };
        let mut s11 = section(format!(
            "{}. Перекодування видів економічної діяльності підприємства у зв'язку з впровадженням NACE 2.1–UA ({table})",
            ed.section_number(11),
        ));
        s11 = s11.child(
            line("1111", "Усього по підприємству", None)
                .child(cell(
                    "1111",
                    "1",
                    "Середня кількість працівників, осіб",
                    Value::Int(total_persons),
                ))
                .child(cell(
                    "1111",
                    "2",
                    "Дохід від реалізації, тис. грн",
                    Value::Tenths(by_col[0].0),
                )),
        );
        for (i, k) in kveds.iter().enumerate() {
            let targets = nace_table.targets(k);
            match targets {
                [t] if t.is_unique() => {
                    s11 = s11.child(
                        line(
                            k,
                            format!("{k} → {} {} ({})", t.code, t.name, t.change),
                            None,
                        )
                        .child(cell(k, "А", "Код за КВЕД-2010", Value::Text(k.clone())))
                        .child(cell(
                            k,
                            "Б",
                            "Назва за NACE 2.1–UA",
                            Value::Text(t.name.clone()),
                        ))
                        .child(cell(
                            k,
                            "В",
                            "Код за NACE 2.1–UA",
                            Value::Text(t.code.clone()),
                        ))
                        .child(cell(
                            k,
                            "1",
                            "Середня кількість працівників, осіб",
                            Value::Int(persons[i]),
                        ))
                        .child(cell(
                            k,
                            "2",
                            "Дохід від реалізації, тис. грн",
                            Value::Tenths(by_col[0].1[i]),
                        )),
                    );
                }
                [] => checks.push(format!(
                    "Розділ XI: класу {k} немає в таблиці відповідності КВЕД-2010 → NACE 2.1-UA"
                )),
                many => {
                    let codes: Vec<String> = many
                        .iter()
                        .map(|t| format!("{} {}", t.code, t.name))
                        .collect();
                    s11 = s11.child(line(
                        k,
                        format!(
                            "{k}: оберіть класи NACE 2.1–UA і розподіліть показники ({})",
                            codes.join("; ")
                        ),
                        None,
                    ));
                    checks.push(format!(
                        "Розділ XI: клас {k} відповідає кільком класам NACE 2.1-UA ({}) — оберіть коди й оцініть розподіл графи 1 ({}) і графи 2 ({})",
                        many.iter().map(|t| t.code.as_str()).collect::<Vec<_>>().join(", "),
                        fmt0(persons[i]),
                        fmt1(by_col[0].1[i])
                    ));
                }
            }
        }
        f.sections.push(s11);
    }

    // The reconciliation with form 2 (Роз'яснення, розд. XIII: гр. 6 ≈ р. 2500 + 2520).
    let elements = units1(s.elements_material_other);
    if elements != g6 {
        f.notices.push(Notice::new(SurveyNotice::Remark, format!(
            "Графа 6 розділу 3 ({}) відрізняється від суми рядків 2500 і 2520 форми № 2 ({}) на {} тис. грн: до графи 6 не входять добові, податки (64), ЄСВ, курсові різниці, сумнівні борги, собівартість валюти, нестачі, штрафи (Роз'яснення, розд. IV.7, XIII)",
            fmt1(g6),
            fmt1(elements),
            fmt1(elements - g6)
        )));
    }
    // Reconciliation with form 2 (Роз'яснення, розд. XIII: ряд. 300 гр. 2 — рахунок 70 або 70 і
    // 71): the revenue without VAT is line 2000 and the operating lease 713.
    let revenue = s
        .activities
        .values()
        .fold(Amount::ZERO, |acc, a| acc + a.revenue);
    let form2 = s.net_revenue + s.lease_income;
    if revenue != form2 {
        f.notices.push(Notice::new(SurveyNotice::Remark, format!(
            "Графа 2 розділу 3 ({}) відрізняється від рядка 2000 форми № 2 з доходом від операційної оренди (713) ({}) на {} грн: перевірте доходи від реалізації поза рахунками 701–704 і 713",
            money(revenue),
            money(form2),
            money(revenue - form2)
        )));
    }
    f.notices.extend(s.notices.iter().cloned());
    f.checks = checks;
    Ok(f)
}

/// Section 8 in whole thousands; the totals are the sums of the rounded rows and «інші зміни»
/// closes every row: end = start + revaluation + received − disposed + other.
fn assets_section(s: &Survey, checks: &mut Vec<String>) -> Node {
    let ed = &s.edition;
    let n14 = ed.asset_columns == 14;
    // columns: (number in № 96, number in № 202, label)
    let cols: Vec<(&str, &str)> = if n14 {
        vec![
            ("1", "Первісна (переоцінена) вартість на початок року"),
            ("2", "Переоцінка (дооцінка +, уцінка –)"),
            ("3", "Вартість активів, що надійшли за рік"),
            ("4", "Із гр. 3 – вартість уведених у дію нових активів"),
            ("5", "Вартість активів, що вибули за рік"),
            ("6", "у тому числі унаслідок продажу"),
            ("7", "у тому числі унаслідок ліквідації"),
            ("8", "із гр. 7 – унаслідок небезпечних подій"),
            (
                "9",
                "пошкодження, знищення, викрадення у результаті збройної агресії Російської Федерації",
            ),
            ("10", "Інші зміни вартості активів за рік (+/–)"),
            ("11", "Первісна (переоцінена) вартість на кінець року"),
            ("12", "Залишкова вартість на початок року"),
            ("13", "Залишкова вартість на кінець року"),
            ("14", "Нараховано амортизації за рік"),
        ]
    } else {
        vec![
            ("1", "Первісна (переоцінена) вартість на початок року"),
            ("2", "Переоцінка (дооцінка +, уцінка –)"),
            ("3", "Вартість активів, що надійшли за рік"),
            ("4", "Із гр. 3 – вартість уведених у дію нових активів"),
            ("5", "Вартість активів, що вибули за рік"),
            ("6", "у тому числі унаслідок продажу"),
            ("7", "у тому числі унаслідок ліквідації"),
            ("8", "із гр. 7 – унаслідок небезпечних подій"),
            ("9", "Інші зміни вартості активів за рік (+/–)"),
            ("10", "Первісна (переоцінена) вартість на кінець року"),
            ("11", "Залишкова вартість на початок року"),
            ("12", "Залишкова вартість на кінець року"),
            ("13", "Нараховано амортизації за рік"),
        ]
    };
    // The exact values of a row by the meaning of the column (UAH).
    let exact = |m: &AssetMoves, land: bool, wip: bool| -> Vec<Amount> {
        let other = m.end - (m.start + m.revaluation + m.received - m.disposed);
        let (rs, re) = if land || wip {
            (m.start, m.end)
        } else {
            (m.start - m.wear_start, m.end - m.wear_end)
        };
        let zero = Amount::ZERO;
        let mut v = vec![
            m.start,
            m.revaluation,
            m.received,
            if wip { zero } else { m.received_new },
            m.disposed,
            m.sold,
            m.liquidated,
            zero,
        ];
        if n14 {
            v.push(zero);
        }
        v.extend([
            other,
            m.end,
            rs,
            re,
            if wip { zero } else { m.depreciation },
        ]);
        v
    };
    let zero = AssetMoves::default();
    let mut rows: Vec<(String, Vec<Amount>)> = Vec::new();
    for (code, _) in S8_ROWS {
        if *code == "1500" && !ed.assets_held_for_sale {
            continue;
        }
        // saturate: a fixed asset line without movements is all zeros
        let m = s.assets.get(*code).unwrap_or(&zero);
        rows.push((
            code.to_string(),
            exact(m, *code == "1160", matches!(*code, "1400" | "1500")),
        ));
    }
    let v = presented_section(&ed.assets, &cols, rows, rounding::WHOLE);
    // saturate: line 1000 without a value is an empty row of the form
    let v1000 = v.get("1000").cloned().unwrap_or_default();
    let mut out = section(format!(
        "{}. Наявність і рух необоротних активів, амортизація (тис. грн у цілих числах)",
        ed.section_number(8)
    ));
    let last = cols.len() - 1;
    for (code, label) in S8_ROWS {
        let Some(v) = v.get(*code) else {
            continue;
        };
        let mut row = line(code, *label, None);
        for (i, (col, clabel)) in cols.iter().enumerate() {
            row = row.child(cell(code, col, clabel, Value::Int(v[i])));
        }
        out = out.child(row);
    }
    // The residual value is not above the original one (Роз'яснення, розд. XIII).
    if v1000.get(last - 1) > v1000.get(last - 3) {
        checks.push("Розділ 8: залишкова вартість на кінець року більша за первісну".into());
    }
    out
}

/// Section 9.1 and 9.2 in whole thousands.
fn capex_section(s: &Survey, checks: &mut Vec<String>) -> Node {
    let ed = &s.edition;
    let cols = [
        ("1", "Капітальні інвестиції (сума гр. 2, 3, 4, 5)"),
        ("2", "придбання та створення нових активів"),
        ("3", "придбання активів, які були у використанні"),
        (
            "4",
            "поліпшення, вдосконалення, реконструкція, модернізація",
        ),
        ("5", "капітальний ремонт"),
        (
            "6",
            "Із гр. 1 – вартість активів, придбаних за договором фінансового лізингу",
        ),
    ];
    // The exact values of a row by the meaning of each column (UAH; гр. 5 is not distinguished from
    // the improvements).
    let rows: Vec<(String, Vec<Amount>)> = S9_ROWS
        .iter()
        .map(|(code, _)| {
            // saturate: a capital investment line without movements is all zeros
            let m = s.capex_rows.get(*code).cloned().unwrap_or_default();
            let v = vec![
                m.total(),
                m.new,
                m.used,
                m.improvement,
                Amount::ZERO,
                m.lease,
            ];
            (code.to_string(), v)
        })
        .collect();
    let v = presented_section(&ed.capex, &cols, rows, rounding::WHOLE);
    // saturate: a capital investment line without a value is zero
    let total = |code: &str| v.get(code).and_then(|r| r.first().copied()).unwrap_or(0);
    let mut out = section(format!(
        "{}. Капітальні інвестиції (без ПДВ, тис. грн у цілих числах)",
        ed.section_number(9)
    ));
    let mut s91 = note("9.1. Розподіл капітальних інвестицій за видами активів");
    for (code, label) in S9_ROWS {
        let Some(v) = v.get(*code) else {
            continue;
        };
        let mut row = line(code, *label, None);
        for (i, (col, clabel)) in cols.iter().enumerate() {
            row = row.child(cell(code, col, clabel, Value::Int(v[i])));
        }
        s91 = s91.child(row);
    }
    out = out.child(s91);
    let gr5 = units1(
        s.activities
            .values()
            .map(|a| a.capex)
            .fold(Amount::ZERO, |x, y| x + y),
    );
    if total("2100") * 10 < gr5 - 5 {
        checks.push(
            "Розділ 9: рядок 2100 гр. 1 має бути не менший за графу 5 рядка 300 розділу 3".into(),
        );
    }
    let mut s92 = note(
        "9.2. ПДВ за окремими видами активів: гр. 1 — сума ПДВ, сплачена у ціні придбання; гр. 2 — із гр. 1 сума податкового кредиту з ПДВ",
    );
    let vat = |rows: &[&str]| -> Amount {
        if rows == ["2000"] {
            return s
                .capex_rows
                .iter()
                .filter(|(k, _)| !is_detail(k))
                .map(|(_, m)| m.vat)
                .fold(Amount::ZERO, |x, y| x + y);
        }
        rows.iter()
            // saturate: a capital investment line without movements has no VAT
            .map(|r| s.capex_rows.get(*r).map_or(Amount::ZERO, |m| m.vat))
            .fold(Amount::ZERO, |x, y| x + y)
    };
    for (code, label, rows) in S92_ROWS {
        let v = units0(vat(rows));
        let capex: i64 = rows.iter().map(|r| total(r)).sum();
        if v > 0 && v * 4 > capex {
            checks.push(format!(
                "Розділ 9.2, рядок {code}: ПДВ більше 25 % капітальних інвестицій за видом активів (Роз'яснення, розд. XI.1)"
            ));
        }
        s92 = s92.child(
            line(code, *label, None)
                .child(cell(
                    code,
                    "1",
                    "Сума ПДВ, сплачена у зв'язку з витратами на капітальні інвестиції",
                    Value::Int(v),
                ))
                .child(cell(
                    code,
                    "2",
                    "Із гр. 1 – сума податкового кредиту з ПДВ",
                    Value::Int(v),
                )),
        );
    }
    out.child(s92)
}

/// The presented values of section 8 or 9.1 ([`rounding::section`]). `rows` holds the exact values
/// of the non-total rows, in the order of the columns `cols`; the totals of the form controls
/// (1000, 1100; 2000, 2100) are added here. Returns row → the values of `cols`.
fn presented_section(
    data: &rounding::SectionRounding,
    cols: &[(&str, &str)],
    rows: Vec<(String, Vec<Amount>)>,
    step: u32,
) -> BTreeMap<String, Vec<i64>> {
    let mut cells: Vec<(String, BTreeMap<String, Amount>)> = rows
        .into_iter()
        .filter(|(code, _)| !data.rows.contains_key(code))
        .map(|(code, v)| {
            let m = cols
                .iter()
                .zip(v)
                .map(|((col, _), x)| ((*col).to_string(), x))
                .collect();
            (code, m)
        })
        .collect();
    // The exact values of the totals: the sums of their rows (each total over rows that are no
    // total, so the order of the formulas does not matter).
    let leaves = |total: &str| -> Vec<String> {
        let mut out = Vec::new();
        let mut stack = vec![total.to_string()];
        while let Some(t) = stack.pop() {
            match data.rows.get(&t) {
                Some(f) => stack.extend(f.split('+').map(|x| x.trim().to_string())),
                None => out.push(t),
            }
        }
        out
    };
    let mut totals = Vec::new();
    for total in data.rows.keys() {
        let parts = leaves(total);
        let mut m: BTreeMap<String, Amount> = BTreeMap::new();
        for (_, v) in cells.iter().filter(|(c, _)| parts.contains(c)) {
            for (col, x) in v {
                *m.entry(col.clone()).or_default() += *x;
            }
        }
        for (col, _) in cols {
            m.entry((*col).to_string()).or_default();
        }
        totals.push((total.clone(), m));
    }
    cells.splice(0..0, totals);
    rounding::section(data, &cells, step)
        .into_iter()
        .map(|(row, v)| {
            let values = cols
                .iter()
                // saturate: a column without a value in the row is zero
                .map(|(col, _)| v.get(*col).copied().unwrap_or(0))
                .collect();
            (row, values)
        })
        .collect()
}

/// The rows «із ряд. …» of section 9.1 (not added to the totals).
fn is_detail(code: &str) -> bool {
    matches!(
        code,
        "2111"
            | "2141"
            | "2142"
            | "2143"
            | "2144"
            | "2151"
            | "2311"
            | "2310"
            | "2315"
            | "2321"
            | "2322"
            | "2323"
            | "2324"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn amt(v: i64) -> Amount {
        Amount::from_int(v)
    }

    #[test]
    fn a_total_keeps_its_rounding_and_its_lines_add_up() {
        // 160 482,52 + 22 828,08 = 183 310,60 → 160,5 + 22,8 = 183,3
        let lines = |v: &[Amount]| -> Vec<(String, Amount)> {
            v.iter()
                .enumerate()
                .map(|(i, a)| (i.to_string(), *a))
                .collect()
        };
        let (t, p) = total_and_lines(
            "300",
            &lines(&[
                Amount::new(Decimal::new(16048252, 2)),
                Amount::new(Decimal::new(2282808, 2)),
            ]),
            rounding::TENTHS,
        );
        assert_eq!((t, p), (1833, vec![1605, 228]));
        // 3 × 3 333 = 9 999 → 10 thousands; the parts give 3 + 3 + 3 = 9, so one takes +1.
        let third = Amount::new(Decimal::new(3333, 0));
        let (t, p) = total_and_lines("300", &lines(&[third, third, third]), rounding::WHOLE);
        assert_eq!(t, 10);
        assert_eq!(p.iter().sum::<i64>(), 10);
        let (t, p) = total_and_lines("300", &lines(&[amt(1250), amt(1250)]), rounding::WHOLE);
        assert_eq!(p.iter().sum::<i64>(), t);
    }

    #[test]
    fn whole_persons_by_shares() {
        assert_eq!(
            apportion_int(
                7,
                &[Exact::new(Decimal::new(6, 0)), Exact::new(Decimal::ONE)]
            ),
            vec![6, 1]
        );
        assert_eq!(
            apportion_int(
                1,
                &[
                    Exact::new(Decimal::new(5, 1)),
                    Exact::new(Decimal::new(5, 1))
                ]
            )
            .iter()
            .sum::<i64>(),
            1
        );
        assert_eq!(apportion_int(0, &[Exact::new(Decimal::ONE)]), vec![0]);
    }

    #[test]
    fn values_as_the_blank_prints_them() {
        assert_eq!(Value::Tenths(17310).text(), "1 731,0");
        assert_eq!(Value::Int(16192).text(), "16 192");
        assert_eq!(Value::Mark(true).text(), "V");
        assert_eq!(Value::Mark(false).text(), "");
        assert_eq!(Value::YesNo(false).text(), "Ні");
        let f = FormValues {
            year: 2026,
            edition: "202".into(),
            order: String::new(),
            deadline: NaiveDate::from_ymd_opt(2027, 3, 1).unwrap(),
            title: String::new(),
            number: String::new(),
            sections: vec![
                section("III".into()).child(line("300", "Усього", None).child(cell(
                    "300",
                    "2",
                    "Дохід",
                    Value::Tenths(195000),
                ))),
                section("VI".into()).child(line("601", "Години", Some(Value::Int(16192)))),
            ],
            checks: Vec::new(),
            notices: Vec::new(),
        };
        assert_eq!(f.value("300", "2"), Some(&Value::Tenths(195000)));
        assert_eq!(f.value("601", "1"), Some(&Value::Int(16192)));
        assert_eq!(f.value("300", "1"), None);
    }

    #[test]
    fn numbers_of_the_blank() {
        assert_eq!(fmt1(17310), "1 731,0");
        assert_eq!(fmt1(-5), "-0,5");
        assert_eq!(fmt0(15320), "15 320");
        assert_eq!(units1(Amount::new(Decimal::new(18331060, 2))), 1833);
        assert_eq!(units0(Amount::from_int(199_500)), 200);
    }
}
