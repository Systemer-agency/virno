//! DPS XML of the financial statements through `regforms` (codes J09…). The simplified statements
//! of a single tax payer in the Derzhstat format (S0110014, S0111007) are in [`s01`], and the
//! import of filed XML into the comparatives is in [`import`]:
//!
//! | Code | Forms | Values |
//! |---|---|---|
//! | J0901107 | 1-м, 2-м (малого підприємства) | тис. грн з одним знаком (`DGdecimal1`) |
//! | J0901205 | 1-мс, 2-мс (мікропідприємства) | тис. грн з одним знаком |
//! | J0900108 | форма № 1 | цілі тис. грн (`DGdecimal0`) |
//! | J0900207 | форма № 2 | цілі тис. грн; розд. IV — цілі (XSD) |
//! | J0900904 | форма № 3 | цілі тис. грн |
//! | J0901005 | форма № 4 | цілі тис. грн, графи 3–10 |
//! | J0901602 | форма № 3-н | цілі тис. грн: графа 3 / 4 — надходження / видаток звітного періоду, 5 / 6 — попереднього року |
//! | J0901301 | форма № 5 (примітки) | цілі тис. грн, `R<код рядка з чотирьох цифр>G<графа>` |
//!
//! `regforms` writes and validates the files and does not round anything: the values are the
//! presented values of algorithm R. Lines «у дужках» (expenses, losses, accumulated depreciation)
//! are written as positive numbers, a loss of a result pair goes into its loss line (2095, 2195,
//! 2295, 2355), and the lines 1420, 2290 and 2350 of the simplified forms may be negative. Columns:
//! in the balance sheet, G3 is the beginning of the year and G4 the end of the period; in the other
//! forms, G3 is the reporting period and G4 the same period of the previous year. Form 3-н
//! (J0901602) splits each signed line into the columns «надходження» (a positive value) and
//! «видаток» (a negative one, written as positive; a line «у дужках» always goes to «видаток»); a
//! line without the other column («Х» on the form: 3505, 3405) keeps its sign. Form 5 (J0901301)
//! writes every filled cell of its sections. The cash flow statement is filed by the method of the
//! accounting policy (`cashFlowMethod`), form 3 or 3-н, and the other one is refused. Who files
//! which form: full statements (НП(С)БО 1) are forms 1, 2 and, for the year, 3 or 3-н, 4, 5
//! ([`crate::queries::package::forms_of`]).

pub mod import;
mod mid_year;
pub mod s01;
pub mod s0400124;

use chrono::NaiveDate;
use engine::prelude::*;
use print::format;
use regforms::forms::{
    Int, J0900108, J0900207, J0900904, J0901005, J0901107, J0901205, J0901602, Tag,
};
use regforms::{FillRequest, Filled, FormData, FormPackage, TaxPeriodKind, Term};

use crate::model::norms::{ANNUAL_DEADLINE, INTERIM_DEADLINE_DAY, MICRO_INTERIM_NOT_FILED};
use rust_decimal::Decimal;

use crate::model::edition::{self, Edition, LineFill, LineKind};
use crate::model::forms::is;
use crate::model::policy::CashFlowMethod;
use crate::queries::run::{Builder, FormRun, units_decimal};
use crate::queries::view::view_lines;
use crate::rules::notices::StatementsNotice;
use engine::notice::Notice;

/// The DPS forms of the statements (the codes of their XSD, `regforms::forms`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementsXml {
    J0901107,
    J0901205,
    J0900108,
    J0900207,
    J0900904,
    J0901005,
    J0901602,
    J0901301,
}

use StatementsXml as X;

impl StatementsXml {
    /// Every form, in the order of registration.
    pub const ALL: &'static [StatementsXml] = &[
        X::J0901107,
        X::J0901205,
        X::J0900108,
        X::J0900207,
        X::J0900904,
        X::J0901005,
        X::J0901602,
        X::J0901301,
    ];

    /// The code of the form (of its XSD).
    pub const fn code(self) -> &'static str {
        match self {
            X::J0901107 => "J0901107",
            X::J0901205 => "J0901205",
            X::J0900108 => "J0900108",
            X::J0900207 => "J0900207",
            X::J0900904 => "J0900904",
            X::J0901005 => "J0901005",
            X::J0901602 => "J0901602",
            X::J0901301 => "J0901301",
        }
    }

    /// The form of a code.
    pub fn parse(code: &str) -> Option<StatementsXml> {
        Self::ALL.iter().copied().find(|f| f.code() == code)
    }

    /// The forms of the statements in the file.
    pub const fn forms(self) -> &'static [&'static str] {
        match self {
            X::J0901107 => &["1-м", "2-м"],
            X::J0901205 => &["1-мс", "2-мс"],
            X::J0900108 => &["1"],
            X::J0900207 => &["2"],
            X::J0900904 => &["3"],
            X::J0901005 => &["4"],
            X::J0901602 => &["3-н"],
            X::J0901301 => &["5"],
        }
    }

    /// The form title.
    pub const fn title(self) -> &'static str {
        match self {
            X::J0901107 => "Фінансова звітність малого підприємства (форми № 1-м, № 2-м)",
            X::J0901205 => "Фінансова звітність мікропідприємства (форми № 1-мс, № 2-мс)",
            X::J0900108 => "Баланс (Звіт про фінансовий стан), форма № 1",
            X::J0900207 => "Звіт про фінансові результати (Звіт про сукупний дохід), форма № 2",
            X::J0900904 => "Звіт про рух грошових коштів (за прямим методом), форма № 3",
            X::J0901005 => "Звіт про власний капітал, форма № 4",
            X::J0901602 => "Звіт про рух грошових коштів (за непрямим методом), форма № 3-н",
            X::J0901301 => "Примітки до річної фінансової звітності, форма № 5",
        }
    }

    /// The norm of the form.
    pub const fn norm(self) -> &'static str {
        match self {
            X::J0901107 => "НП(С)БО 25, наказ Мінфіну від 25.02.2000 № 39, додаток 1; п. 46.2 ПКУ",
            X::J0901205 => "НП(С)БО 25, наказ Мінфіну від 25.02.2000 № 39, додаток 2; п. 46.2 ПКУ",
            X::J0900108 | X::J0900207 | X::J0900904 | X::J0901005 | X::J0901602 => {
                "НП(С)БО 1, наказ Мінфіну від 07.02.2013 № 73, додаток 1; п. 46.2 ПКУ"
            }
            X::J0901301 => {
                "Наказ Мінфіну від 29.11.2000 № 302 «Про примітки до річної фінансової звітності»; НП(С)БО 1; п. 46.2 ПКУ"
            }
        }
    }

    /// `HPERIOD` of the form (the notes have none).
    pub const fn period(self) -> Option<Tag<String>> {
        match self {
            X::J0901107 => Some(J0901107::HPERIOD),
            X::J0901205 => Some(J0901205::HPERIOD),
            X::J0900108 => Some(J0900108::HPERIOD),
            X::J0900207 => Some(J0900207::HPERIOD),
            X::J0900904 => Some(J0900904::HPERIOD),
            X::J0901005 => Some(J0901005::HPERIOD),
            X::J0901602 => Some(J0901602::HPERIOD),
            X::J0901301 => None,
        }
    }

    /// `HPERIOD1` / `HZY1`: in a file that holds both forms, the period of the income statement
    /// (the balance sheet takes `HPERIOD`).
    pub const fn income_period(self) -> Option<(Tag<String>, Tag<Int>)> {
        match self {
            X::J0901107 => Some((J0901107::HPERIOD1, J0901107::HZY1)),
            X::J0901205 => Some((J0901205::HPERIOD1, J0901205::HZY1)),
            X::J0900108 | X::J0900207 | X::J0900904 | X::J0901005 | X::J0901602 | X::J0901301 => {
                None
            }
        }
    }

    /// `H01` «складено за положеннями (стандартами) бухгалтерського обліку» (form 1).
    pub const fn standards_mark(self) -> Option<Tag<bool>> {
        match self {
            X::J0900108 => Some(J0900108::H01),
            X::J0901107
            | X::J0901205
            | X::J0900207
            | X::J0900904
            | X::J0901005
            | X::J0901602
            | X::J0901301 => None,
        }
    }

    /// The form of the cash flow statement (filed by the method of the accounting policy).
    pub const fn is_cash_flow(self) -> bool {
        match self {
            X::J0900904 | X::J0901602 => true,
            X::J0901107 | X::J0901205 | X::J0900108 | X::J0900207 | X::J0901005 | X::J0901301 => {
                false
            }
        }
    }
}

/// The DPS form of the cash flow statement of a method of the accounting policy.
fn cash_flow_code(method: CashFlowMethod) -> StatementsXml {
    match method {
        CashFlowMethod::Direct => X::J0900904,
        CashFlowMethod::Indirect => X::J0901602,
    }
}

/// `HPERIOD` of a balance sheet: «31 грудня».
pub fn balance_period_text(to: NaiveDate) -> String {
    format!(
        "{} {}",
        chrono::Datelike::day(&to),
        format::month_genitive(chrono::Datelike::month(&to))
    )
}

/// `HPERIOD` / `HPERIOD1` of a period statement: «Рік», «I квартал», «Півріччя», «9 місяців».
pub fn period_text(to: NaiveDate) -> &'static str {
    match chrono::Datelike::month(&to) {
        3 => "I квартал",
        6 => "Півріччя",
        9 => "9 місяців",
        _ => "Рік",
    }
}

/// Presented value of a line in the units of the XSD (thousands; one decimal for step 100).
pub(crate) fn xml_value(units: i64, step: u32) -> Decimal {
    let mut v = units_decimal(units, step);
    if step == 100 {
        v.rescale(1);
    }
    v
}

/// Writes the lines of a line form: `R<code>G3`, `R<code>G4`.
fn put_lines(d: &mut FormData, schema: &regforms::xsd::Schema, run: &FormRun, columns: &[&str]) {
    for v in view_lines(run) {
        if v.def.kind == LineKind::Header || v.def.section == "eps" || v.def.fill == LineFill::Blank
        {
            continue;
        }
        for (i, key) in columns.iter().enumerate() {
            let Some(g) = run.edition.xml.as_ref().and_then(|x| x.columns.get(i)) else {
                continue;
            };
            let tag = format!("R{}{g}", v.code);
            if !regforms::document::has_body_tag(schema, &tag) {
                continue;
            }
            let units = v.units(run, key);
            if units != 0 {
                d.set(&tag, xml_value(units, run.edition.step));
            }
        }
    }
}

/// Writes the lines of form 3-н: a signed line goes to «надходження» (`G3` / `G5`) when positive
/// and to «видаток» (`G4` / `G6`, written as positive) when negative; a line «у дужках» (paid,
/// spent) is «видаток». When the form has no such column («Х»), the value keeps its sign in the
/// other one (3505 амортизація, 3405 залишок на початок року).
fn put_indirect(d: &mut FormData, schema: &regforms::xsd::Schema, run: &FormRun) {
    let has = |tag: &str| regforms::document::has_body_tag(schema, tag);
    for v in view_lines(run) {
        if v.def.kind == LineKind::Header || v.def.fill == LineFill::Blank {
            continue;
        }
        for (key, inflow, outflow) in [("current", "G3", "G4"), ("previous", "G5", "G6")] {
            let u = v.units(run, key);
            if u == 0 {
                continue;
            }
            let (tin, tout) = (
                format!("R{}{inflow}", v.code),
                format!("R{}{outflow}", v.code),
            );
            let (tag, value) = if v.def.bracket {
                if has(&tout) { (tout, u) } else { (tin, -u) }
            } else if u > 0 {
                if has(&tin) { (tin, u) } else { (tout, -u) }
            } else if has(&tout) {
                (tout, -u)
            } else {
                (tin, u)
            };
            if has(&tag) {
                d.set(&tag, xml_value(value, run.edition.step));
            }
        }
    }
}

/// Writes the filled cells of the form 5 sections: `R<row code, 4 digits>G<column>`.
fn put_notes(d: &mut FormData, schema: &regforms::xsd::Schema, run: &FormRun) {
    for def in &run.edition.tables {
        let Some(t) = run.table(&def.code) else {
            continue;
        };
        for r in def.rows.iter().filter(|r| r.has_value()) {
            for c in &def.columns {
                let tag = format!("R{:0>4}G{}", r.code, c.key);
                let u = t.units(&r.code, &c.key);
                if u != 0 && regforms::document::has_body_tag(schema, &tag) {
                    d.set(&tag, xml_value(u, run.edition.step));
                }
            }
        }
    }
}

/// Sets `HPERIOD` of the form (the notes have no such field, so there is nothing to fill).
fn put_period(d: &mut FormData, form: StatementsXml, text: String) {
    if let Some(tag) = form.period() {
        d.put(tag, text);
    }
}

pub(crate) fn require_xml(ed: &Edition, code: &str) -> Result<()> {
    match &ed.xml {
        Some(x) if x.form == code => Ok(()),
        _ => Err(Error::business(format!(
            "Для видання {} XSD форми {code} ще не опубліковано: сформуйте XML після оновлення схем ДПС або оберіть видання форми, чинне для XSD",
            ed.id()
        ))),
    }
}

/// Interim periods of the statements (I квартал, півріччя, 9 місяців).
pub(crate) const INTERIM: &[TaxPeriodKind] = &[
    TaxPeriodKind::Quarter,
    TaxPeriodKind::HalfYear,
    TaxPeriodKind::NineMonths,
];

/// The deadline of the interim statements filed on their own (Порядок № 419, п. 5 абз. 5: «не
/// пізніше 30 числа місяця, що настає за звітним кварталом» з 01.01.2022, and the day is the norm
/// [`INTERIM_DEADLINE_DAY`]; п. 10: з неробочого дня на перший робочий). The interim statements go
/// to the tax office only with a quarterly profit tax return, by its deadline (п. 46.2 ПКУ, п. 5
/// абз. 6 Порядку): the package of the return (`LINKED_DOCS`) has the deadline of the return. Which
/// format the bodies of statistics take (a form of Держстат or J09… through «Єдине вікно») is
/// unverified.
pub const INTERIM_NOTE: &str = "Окремо від декларації з податку на прибуток проміжна фінансова звітність подається органу державної статистики до числа місяця, що настає за кварталом, яке встановлює п. 5 абз. 5 Порядку № 419 (з вихідного — на перший робочий день, п. 10). До ДПС квартальну звітність подають лише разом з квартальною декларацією з податку на прибуток — у строк декларації (п. 46.2 ПКУ).";

/// The deadline of the annual statements of a micro or small enterprise filed on their own (Порядок
/// № 419 п. 5 абз. 1: «не пізніше 28 лютого року, що настає за звітним роком», the norm
/// [`ANNUAL_DEADLINE`]; п. 10). Filed with the annual profit tax return, they are due by the
/// deadline of the return (п. 46.2 ПКУ).
pub const ANNUAL_NOTE: &str = "Окремо від декларації з податку на прибуток річна фінансова звітність мікро- і малого підприємства подається наступного року в день, який встановлює п. 5 абз. 1 Порядку № 419 (з вихідного — на перший робочий день, п. 10). Разом з річною декларацією з податку на прибуток — у строк декларації (п. 46.2 ПКУ).";

/// A micro enterprise files the annual statements only (Порядок № 419 п. 2 абз. 16: «подають
/// … скорочену за показниками річну фінансову звітність»).
pub const MICRO_INTERIM_NOTE: &str = "Строку подання немає: мікропідприємство проміжної фінансової звітності не подає — лише річну (п. 2 абз. 16 Порядку № 419; тимчасове рішення, правило уточнюється). Проміжну звітність можна скласти й подати: ДПС приймає її разом із квартальною декларацією з прибутку (ЗІР 102.20.02 № 44380), Держстат має квартальну форму № 1-мс; окремо органу статистики — до числа місяця після кварталу, яке встановлює п. 5 абз. 5 Порядку № 419.";

/// Sets the deadline of the interim statements filed on their own: the day of the month after the
/// quarter (the norm [`INTERIM_DEADLINE_DAY`], п. 5 абз. 5 Порядку № 419), moved off a day off
/// (п. 10).
pub(crate) fn interim_deadline(pkg: FormPackage) -> FormPackage {
    pkg.deadline_moved(
        INTERIM,
        Term::DayOfNextMonth(INTERIM_DEADLINE_DAY),
        INTERIM_NOTE,
    )
}

/// The interim periods of the statements of a micro enterprise are not filed while the switch
/// [`MICRO_INTERIM_NOT_FILED`] is on (п. 2 Порядку № 419).
pub(crate) fn micro_interim(pkg: FormPackage) -> FormPackage {
    pkg.deadline_moved(
        INTERIM,
        Term::NotFiled(MICRO_INTERIM_NOT_FILED),
        MICRO_INTERIM_NOTE,
    )
}

/// The warning for an interim package filed on its own.
fn interim_warning(code: &str, day: u32) -> Notice {
    Notice::new(
        StatementsNotice::InterimSeparateFiling,
        format!(
            "Квартальна фінансова звітність окремо від декларації з податку на прибуток подається органу державної статистики до {day} числа місяця, що настає за кварталом (п. 5 абз. 5 Порядку № 419). XML {code} — документ ДПС: до ДПС квартальну звітність подають разом з квартальною декларацією з податку на прибуток (п. 46.2 ПКУ), а резидент Дія Сіті на особливих умовах і річний платник квартальної декларації не подають. Формат подання органу статистики (форма Держстату через «Єдине вікно» чи «Кабінет респондента») — перевірте"
        ),
    )
}

/// The remarks that a statement form gives the package filled from it: its errors (the package is
/// still filled, and the error is reported in it too) and the header warnings that the XML carries.
pub(crate) fn form_remarks(run: &FormRun) -> Vec<Notice> {
    let errors = run
        .errors()
        .map(|e| Notice::new(StatementsNotice::PackageStatementError, e.message.clone()));
    let header = run
        .header_warnings()
        .map(|e| Notice::new(StatementsNotice::EmployeesCardDiffers, e.message.clone()));
    errors.chain(header).collect()
}

/// The fill function of a statements form.
pub fn fill(ctx: &ReadCtx<'_>, req: &FillRequest, code: &str) -> Result<Filled> {
    let form = StatementsXml::parse(code)
        .ok_or_else(|| Error::internal(format!("невідома форма {code}")))?;
    let forms = form.forms();
    let to = req.period.last_day();
    // A single tax payer files the simplified statements on their own as S0110014 / S0111007 (ЗІР
    // № 42153).
    if let Some(refusal) = s01::single_tax_refusal(ctx, req, code)? {
        return Err(refusal);
    }
    let schema =
        regforms::schemas::schema(code).map_err(|e| Error::internal(format!("XSD {code}: {e}")))?;
    let mut b = Builder::new(ctx, &req.org)?;
    if form.is_cash_flow() {
        let method = b.policy(to)?.cash_flow_method;
        let filed = cash_flow_code(method);
        if filed != form {
            return Err(Error::field(
                "form",
                format!(
                    "За обліковою політикою звіт про рух грошових коштів складається {} (форма {}, {}): форма {code} не подається (НП(С)БО 1; облікова політика «Звіт про рух грошових коштів складати»)",
                    match method {
                        CashFlowMethod::Direct => "прямим методом",
                        CashFlowMethod::Indirect => "непрямим методом",
                    },
                    match method {
                        CashFlowMethod::Direct => "№ 3",
                        CashFlowMethod::Indirect => "№ 3-н",
                    },
                    filed.code(),
                ),
            ));
        }
    }
    let mut d = FormData::new(code);
    let mut warnings = Vec::new();
    let mut kinds = Vec::new();
    for statement in forms {
        let run = b.form(statement, to, None)?;
        require_xml(run.edition, code)?;
        kinds.push(run.edition.kind);
        match run.edition.kind {
            edition::FormKind::Balance => {
                put_period(&mut d, form, balance_period_text(to));
                put_lines(&mut d, &schema, &run, &["begin", "end"]);
                if let Some(mark) = form.standards_mark() {
                    // складено за положеннями (стандартами) бухгалтерського обліку
                    d.put(mark, true);
                }
            }
            edition::FormKind::Income => {
                match form.income_period() {
                    Some((period, year)) => {
                        d.put(period, period_text(to).to_string());
                        d.put(year, Int::from(chrono::Datelike::year(&to)));
                    }
                    None => put_period(&mut d, form, period_text(to).to_string()),
                }
                put_lines(&mut d, &schema, &run, &["current", "previous"]);
                // Section IV: whole numbers only in the XSD (DGdecimal0).
                for (col, g) in [("current", "G3"), ("previous", "G4")] {
                    if let Some(e) = run.eps.get(col) {
                        d.set(&format!("R{}{g}", is::AVERAGE_SHARES), e.average.decimal());
                        d.set(
                            &format!("R{}{g}", is::ADJUSTED_SHARES),
                            e.adjusted.decimal(),
                        );
                        if !e.per_share.decimal().is_zero()
                            || !e.dividends_per_share.decimal().is_zero()
                        {
                            warnings.push(Notice::new(
                                StatementsNotice::EpsNotInXml,
                                "Рядки 2610–2650 (прибуток і дивіденди на акцію, гривні з копійками) не передано: XSD J0900207 допускає лише цілі числа",
                            ));
                        }
                    }
                }
            }
            edition::FormKind::CashFlow => {
                put_period(&mut d, form, period_text(to).to_string());
                put_lines(&mut d, &schema, &run, &["current", "previous"]);
            }
            edition::FormKind::CashFlowIndirect => {
                put_period(&mut d, form, period_text(to).to_string());
                put_indirect(&mut d, &schema, &run);
            }
            edition::FormKind::Notes => put_notes(&mut d, &schema, &run),
            edition::FormKind::Equity => {
                put_period(&mut d, form, period_text(to).to_string());
                if let (Some(def), Some(t)) = (run.edition.table("4"), run.table("4")) {
                    for r in def.rows.iter().filter(|r| r.has_value()) {
                        for c in &def.columns {
                            let tag = format!("R{}G{}", r.code, c.key);
                            let u = t.units(&r.code, &c.key);
                            if u != 0 && regforms::document::has_body_tag(&schema, &tag) {
                                d.set(&tag, xml_value(u, run.edition.step));
                            }
                        }
                    }
                }
            }
        }
        warnings.extend(form_remarks(&run));
    }
    // The books started after 1 January, so the turnovers of the year are not all there. The
    // statements package says this itself, not again in the return it is attached to (one remark of
    // the form per period in the review «regforms.controls»).
    if req.linked_to.is_none()
        && let Some(w) = mid_year::warning(ctx, req, &kinds)?
    {
        warnings.insert(0, w);
    }
    if req.linked_to.is_none() && INTERIM.contains(&req.period.kind()) && form != X::J0901205 {
        warnings.push(interim_warning(
            code,
            INTERIM_DEADLINE_DAY.on(ctx, req.period.last_day())?,
        ));
    }
    let mut filled = Filled::new(d);
    for n in warnings {
        filled = filled.notice(n);
    }
    Ok(filled)
}

/// Declares for `regforms` ([`regforms::audience`]) who files the financial statements: a legal
/// entity (Закон № 996-XIV ст. 2, 11; a ФОП does not draw them up).
pub(crate) fn filed_by_legal_entities(package: FormPackage) -> FormPackage {
    package.filed_when(
        engine::Visibility::legal_entity(),
        "ФОП не складає фінансової звітності (Закон № 996-XIV, ст. 2, 11)",
    )
}

/// Registers the DPS forms of the statements.
pub fn register(m: &mut ModuleBuilder<'_>) {
    // The DPS forms sit on the tab of the profit tax return they are filed with (п. 46.2 ПКУ), and
    // the forms of Держстат on their own.
    m.contribute::<regforms::FormAreas>(regforms::FormArea::new(
        engine::closing::FORMS_AREA,
        engine::closing::FORMS_AREA_LABEL,
    ));
    for form in StatementsXml::ALL.iter().copied() {
        let code = form.code();
        let mut pkg = FormPackage::new(code)
            .title(form.title())
            .norm(form.norm())
            .valid_from(kernel::period!(2021, 1));
        pkg = match form {
            // The cash flow (3, 3-н) and the notes take no data before the start: the fill names
            // them.
            X::J0900904 | X::J0901602 | X::J0901301 => {
                pkg.from_year_start(&[TaxPeriodKind::Year], regforms::WarnedByFill /* the fill names the statements of turnovers of the package (mid_year.rs, FOP-L10) */)
            }
            // Form 4 takes the result and the changes of equity «до початку обліку».
            X::J0901005 => pkg.from_year_start(&[TaxPeriodKind::Year], regforms::PreStart::Include /* `Builder::pre_start_equity`; without the turnovers the fill says so (mid_year.rs) */),
            // The balance and the income statement take the year through the frame.
            X::J0901107 | X::J0901205 | X::J0900108 | X::J0900207 => pkg.from_year_start(&[
                TaxPeriodKind::Quarter,
                TaxPeriodKind::HalfYear,
                TaxPeriodKind::NineMonths,
                TaxPeriodKind::Year,
            ], regforms::PreStart::Include /* form 2 takes the turnovers «до початку обліку» (compute::income), form 1 the state at the beginning of the year; without the turnovers the fill says so (mid_year.rs) */),
        };
        // Deadlines of the statements filed on their own; statements filed with the profit tax
        // return take the deadline of the return (its package).
        pkg = match form {
            X::J0901107 => interim_deadline(pkg).deadline_moved(
                &[TaxPeriodKind::Year],
                Term::DayOfNextYear(ANNUAL_DEADLINE),
                ANNUAL_NOTE,
            ),
            X::J0901205 => micro_interim(pkg).deadline_moved(
                &[TaxPeriodKind::Year],
                Term::DayOfNextYear(ANNUAL_DEADLINE),
                ANNUAL_NOTE,
            ),
            // Full statements: the interim ones are due by the day of п. 5 абз. 5; the annual
            // deadline depends on the category (28 February, 1 June — п. 5 абз. 2, 4) and stays
            // that of the return.
            X::J0900108 | X::J0900207 => interim_deadline(pkg),
            // The annual forms of the full statements: the deadline of the return.
            X::J0900904 | X::J0901005 | X::J0901602 | X::J0901301 => pkg,
        };
        let pkg = filed_by_legal_entities(pkg);
        m.contribute::<regforms::RegForms>(regforms::registry::form(pkg, move |ctx, req| {
            fill(ctx, req, code)
        }));
    }
    // The simplified statements of a single tax payer in the format of Derzhstat.
    s01::register(m);
    // Держстат: № 1-підприємництво (S0400124) з тих самих значень, що звіт `statements.enterprise_survey`
    s0400124::register(m);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn period_texts() {
        let d = |s: &str| kernel::parse_date(s).unwrap();
        assert_eq!(balance_period_text(d("2026-12-31")), "31 грудня");
        assert_eq!(balance_period_text(d("2026-09-30")), "30 вересня");
        assert_eq!(period_text(d("2026-12-31")), "Рік");
        assert_eq!(period_text(d("2026-03-31")), "I квартал");
    }
}
