//! A form package: what a module registers.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use kernel::{Amount, Id, Period};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::blank::{GraphSpec, LineTag, TableSpec};
use crate::checks::Check;
use crate::document::{DocState, FieldSpec, FormData};
use crate::format::XmlFormat;
use crate::period::ReportPeriod;
use crate::schemas;
use crate::tax_office::TaxOffice;
use crate::taxpayer::Taxpayer;
use crate::year_start::{FromYearStart, InYear, YearStartRule};
use engine::Error;
use engine::calendar::{FilingPeriod, NormCalendar, StatCalendarRow};
use engine::norms::{Norm, NormList, NormSwitch, NotInForce};
use kernel::TaxPeriodKind;

/// Description of a DPS or Derzhstat form as data: code, format, periods, validity, annexes,
/// field descriptions and arithmetic controls. The XSD (and with it `C_DOC`, `C_DOC_SUB`, `C_DOC_VER` and the order of
/// elements) comes from the embedded schemas of `engine/crates/regforms/xsd`.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformFormPackage")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent properties of a package of a form, each declared by its own attribute of the description"
)]
pub struct FormPackage {
    /// Form code = XSD name (`J0200126`, `S0301016`).
    pub code: String,
    /// The format of the documents: the DPS (наказ № 729) or Derzhstat (`S…` forms), from the
    /// embedded schema.
    pub format: XmlFormat,
    /// Ukrainian title shown in the list of reports.
    pub title: String,
    /// Legal basis of the form (наказ, норма ПКУ), shown to the user.
    pub norm: String,
    /// Kinds of periods the form is filed for.
    pub period_kinds: Vec<TaxPeriodKind>,
    /// First reporting period (its last month) the form applies to (`SPR_VER` of the DPS).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub valid_from: Option<Period>,
    /// Last reporting period the form applies to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub valid_to: Option<Period>,
    /// The form is made for one source document (tax invoice, adjustment, hiring notice): the
    /// request must name it (`document`). The value is the document type, for the client.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub per_document: Option<String>,
    /// A document-based form that goes into the monthly ZIP of documents for the software that
    /// signs and registers them (M.E.Doc; `regforms.documents.export`): ЄРПН tax invoices and
    /// adjustments, but not a hiring notice or a clarifying calculation, which are filed on their
    /// own.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub monthly_batch: bool,
    /// Annexes the fill function may return (codes of the same `engine/crates/regforms/xsd` folder).
    pub annexes: Vec<String>,
    /// Other registered forms filed together with this one and linked through `LINKED_DOCS`
    /// (the profit tax return links the financial statements, п. 46.2 ПКУ).
    pub linked: Vec<String>,
    /// The layout of the official form by form code (main form and annexes): every line and table
    /// column, in the order of the form ([`crate::blank`]).
    pub fields: BTreeMap<String, Vec<FieldSpec>>,
    /// The tables of the official form by form code ([`TableSpec`]); their columns are in
    /// [`FormPackage::fields`].
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub tables: BTreeMap<String, Vec<TableSpec>>,
    /// The names of the line columns by form code ([`GraphSpec`]).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub graphs: BTreeMap<String, Vec<GraphSpec>>,
    /// Arithmetic and cross-form controls.
    pub checks: Vec<Check>,
    /// Fill the standard header fields of the body from the organization card and the request
    /// when the fill function did not set them (see [`crate::autofill`]).
    pub auto_fill: bool,
    /// The form has no deadline counted from a period (forms made for a document).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_deadline: bool,
    /// The module report the values come from, for the breakdown «line of the form → report».
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<ReportSource>,
    /// Request parameters that distinguish several documents of the form for the same period, each
    /// with its own journal history: the land declaration is filed separately for every territorial
    /// community and kind of payment (примітка 1 до форми J0602008). If empty, there is one
    /// document per period (and `C_DOC_CNT`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keyed_by: Vec<String>,
    /// A document-based form ([`FormPackage::per_document`]) of which a period may have several,
    /// each a separate document that does not replace another. Example: the hiring notice J3001005,
    /// since постанова КМУ № 413 requires a notice for every hire. Otherwise the notice for a
    /// month's second hiring order would be rejected as «уже вивантажено», and the offered «звітний
    /// новий» would replace the first employee's notice. The source document is part of the
    /// submission key, so every document has its own `C_DOC_CNT` and journal history, and filing
    /// the same document again is still numbered «звітний новий» relative to its own first filing.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub keyed_by_document: bool,
    /// Request parameters the client asks the user for (`params.<name>`): the territorial
    /// community, the kind of payment, the «починаючи з» dates of a local tax declaration.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<engine::FieldMeta>,
    /// The state written to `C_DOC_STAN` (and `LINKED_DOCS`) of every file in the package,
    /// regardless of the requested state. For a form that is itself a correction (the clarifying
    /// VAT calculation J0217026 is «уточнюючий», state 3) and is numbered as a separate document.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_state: Option<DocState>,
    /// Annexes taken from the folder of another package (the annexes of the VAT return filed with
    /// the clarifying calculation, Порядок № 21 розд. VI п. 8).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub foreign_annexes: Vec<String>,
    /// Filing rules for the form's period kinds that replace the general rule of п. 49.18 ПКУ. The
    /// module that owns the form keeps them as versioned norms («з якого періоду не подають, до
    /// якого числа подають»), not as part of the XML structure. For example, financial statements
    /// filed separately go to the bodies of statistics by the 30th of the month after the quarter
    /// and by 28 February after the year (Порядок № 419 п. 5 абз. 1, 5), Держстат forms by the day
    /// on their official form, and annual local tax declarations by a day of the year itself. The
    /// first applicable rule of a period kind decides ([`FormPackage::deadline_for`]); the client
    /// sees them as [`PeriodDeadline`]s, one per norm version ([`FormPackage::period_deadlines`]).
    #[serde(skip)]
    pub deadline_rules: Vec<DeadlineRule>,
    /// The Держстат submission calendar for a Держстат form (a norm-list of the module that owns
    /// it) and the form's row there ([`FormPackage::stat_calendar`]). Its date replaces the day on
    /// the official form ([`NormCalendar::stat_form_due`]).
    #[serde(skip)]
    #[schemars(skip)]
    pub stat_calendar: Option<StatCalendarSource>,
    /// New editions of the official form whose electronic format (XSD) the ДПС has not published
    /// yet. From their periods on, the file is still built with this XSD (the version the ДПС
    /// version directory (`SPR_VER`) accepts with no last period), and the package warns. The
    /// editions are not part of the API; the warning is.
    #[serde(skip)]
    pub pending_editions: Vec<PendingEdition>,
    /// Which payer the form is for, when the DPS has a separate form for a legal entity and for a
    /// ФОП ([`FormPackage::for_payer`]); `None` means any. `regforms.form.list` returns it as
    /// `payerKind`.
    #[serde(skip)]
    pub payer: Option<crate::audience::PayerKind>,
    /// Who files the form: conditions on the organization's profile and its tax status in the
    /// reporting period ([`FormPackage::filed_when`]); empty means every organization.
    #[serde(skip)]
    pub filed_when: Vec<crate::audience::FilingCondition>,
    /// The module that owns the form shows its deadlines in its own calendar (the single tax
    /// payer's tax calendar, the local tax calendar), so the reporting calendar
    /// ([`crate::calendar`]) leaves the form out and a deadline is never shown twice.
    #[serde(skip)]
    pub own_calendar: bool,
    /// Which periods of its kinds the organization files the form for, when its profile does not
    /// tell ([`FormPackage::filed_for`]): a yearly payer of the profit tax files the year only.
    #[serde(skip)]
    #[schemars(skip)]
    pub filed_for: Option<FiledFor>,
    /// The module that contributed the form, set by the registry ([`crate::registry::RegForms`]).
    /// [`FormPackage::files_period`] runs the [`FormPackage::filed_for`] rule as that module,
    /// because the rule reads the module's tables (the module table guard).
    #[serde(skip)]
    #[schemars(skip)]
    pub owner: Option<engine::platform::acting::ModuleScope>,
    /// Taxes the form declares, whose payment is due for its period ([`FormPackage::pays`]): the
    /// reporting calendar shows their payment deadlines with the amount due from the books.
    #[serde(skip)]
    #[schemars(skip)]
    pub payments: Vec<TaxPayment>,
    /// How an annual form handles a year whose books started after 1 January
    /// ([`FormPackage::from_year_start`]); `None` for a form within a year.
    #[serde(skip)]
    #[schemars(skip)]
    pub year_start: Option<YearStartRule>,
}

/// Whether the organization files the form for a period (`true` if it does): the rule of the module
/// that owns the form ([`FormPackage::filed_for`]). Must not write.
pub type FiledFor = fn(&engine::ReadCtx<'_>, &Id, &ReportPeriod) -> engine::Result<bool>;

/// A tax the form declares, paid by the term [`PayTerm`] counted from its period
/// ([`FormPackage::pays`]).
#[derive(Debug, Clone, Copy)]
pub struct TaxPayment {
    /// The tax of the catalog `tax` (its account and the subconto `tax` of the books).
    pub tax: engine::accounting::catalogs::Predefined<engine::kinds::Tax>,
    pub term: PayTerm,
    /// The form declares the tax in whole hryvnias ([`FormPackage::pays_in_whole_hryvnias`]): the
    /// sum to pay for a period is the accrual in the books rounded to the hryvnia, as the return
    /// states it and the payer pays it. The rounding kopecks are neither a debt nor an overpayment
    /// in the next period. `false` means with kopecks (the payroll return J0500111).
    pub whole_hryvnias: bool,
    /// The sum as the return itself makes it, when it is not the rounded accrual of the books
    /// ([`FormPackage::pays_as_declared`]).
    pub declared: Option<DeclaredNet>,
}

/// The net a return declares for its period — liabilities less the credit, a negative value of an
/// earlier period not counted — given the net accrual of the books for the period: the rule of the
/// module that owns the form ([`FormPackage::pays_as_declared`]). `None`: the return does not tell
/// it (the books hold an entry it does not know): the rounded accrual is taken. Must not write.
pub type DeclaredNet =
    fn(&engine::ReadCtx<'_>, &Id, &ReportPeriod, Amount) -> engine::Result<Option<Amount>>;

/// When a tax declared by a form is paid.
#[derive(Debug, Clone, Copy)]
pub enum PayTerm {
    /// Within the number of days set by п. 57.1 ПКУ after the last filing day of the form (абз. 1,
    /// the norm `tax_payment_days`). The days are counted from the day set by the Code or, with the
    /// policy option `tax.paymentDueFromMovedDeadline`, from the day moved off a day off. A last
    /// payment day that falls on a day off moves to the next operational day (абз. 13 п. 57.1).
    AfterFiling,
    /// No later than the norm's day of the month after the period, inclusive; a day off moves it to
    /// the next working day (ЄСВ, ч. 8 ст. 9 Закону № 2464-VI; Інструкція № 449 розд. IV п. 5).
    DayOfNextMonth(Norm<u32>),
}

/// A new edition of an official form, approved by an order, whose electronic format (XSD) the ДПС
/// has not published yet. Under п. 46.6 ПКУ a changed form applies «для складання звітності за
/// податковий період, що настає за податковим періодом, у якому відбулося їх оприлюднення»; under
/// п. 50.1 ПКУ a clarifying return is filed on the form in force on the day of filing. This is
/// dated data: when the new XSD is published, it becomes a separate package (`valid_from`), this
/// one gets `valid_to`, and the record is removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingEdition {
    /// The order that changed the official form, with its publication: «наказ Мінфіну від
    /// 08.06.2026 № 300 (Офіційний вісник України від 10.07.2026)».
    pub act: String,
    /// The official publication date, when the order takes effect (a clarifying return filed from
    /// this day is on the new form, п. 50.1 ПКУ).
    pub published: NaiveDate,
    /// The last month of the first reporting period of the new edition (п. 46.6 ПКУ).
    pub first_period: Period,
    /// What the new form has that a file built with the current XSD cannot hold.
    pub changes: String,
    /// Where and when the absence of the new XSD was checked.
    pub checked: String,
}

/// A form's deadline for some period kinds, from a given reporting period on: day `day` of the
/// `monthsAfter`-th month after the period, moved off a day off; without `day`, the form is not
/// filed for them.
// One version of the norm of a [`DeadlineRule`], as the client sees it; the day is capped at the
// last day of that month and moved off a day off to the next working day. `day` = `None`: for
// example, the interim statements of a micro enterprise. A plain comment because of the
// `api.module regforms` budget (`MODULE_FULL_BUDGET`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformPeriodDeadline")]
pub struct PeriodDeadline {
    pub period_kinds: Vec<TaxPeriodKind>,
    /// First reporting period (its last month) the rule applies to: the month the version of the
    /// norm is in force from.
    pub valid_from: Period,
    /// 1 means the month after the period.
    pub months_after: u32,
    /// Day of that month; `None` if the form has no filing deadline for these periods.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day: Option<u32>,
    /// To whom and by which norm, shown to the accountant next to the deadline.
    pub note: String,
}

/// What a filing rule of a package reads ([`DeadlineRule`]): a norm of the module that owns the
/// form, or the days of п. 49.18 ПКУ of one filing period.
#[derive(Debug, Clone, Copy)]
pub enum Term {
    /// The day of the month after the period, capped at its last day: «не пізніше 30 числа
    /// місяця, що настає за звітним кварталом», «не пізніше 7-го числа місяця, наступного за
    /// звітним».
    DayOfNextMonth(Norm<u32>),
    /// [`Term::DayOfNextMonth`] for a norm that is «не діє» before its first version (an official
    /// form the program has from some date): a period with no version passes to the next rule, so
    /// this rule gives no deadline.
    DayOfNextMonthInForce(Norm<u32, NotInForce>),
    /// A day of the year after the period, `ММ-ДД`: «не пізніше 28 лютого року, що настає за
    /// звітним роком».
    DayOfNextYear(Norm<String>),
    /// [`Term::DayOfNextYear`] of a norm «не діє» before its first version (a form the program has
    /// from some report): a period without a version passes to the next rule.
    DayOfNextYearInForce(Norm<String, NotInForce>),
    /// A day within the period's own year, `ММ-ДД`, read on 1 January of that year: annual local
    /// tax declarations «не пізніше 20 лютого» of the same year (пп. 266.7.5, 267.6.4, п. 286.2
    /// ПКУ).
    DayOfYear(Norm<String>),
    /// [`Term::DayOfYear`] of a norm «не діє» before its first version (a tax the program computes
    /// from some year): a period without a version passes to the next rule.
    DayOfYearInForce(Norm<String, NotInForce>),
    /// The п. 49.18 ПКУ number of days of the given filing period, for every period kind of the
    /// rule: a group 3 single tax payer's annual return is also filed within the quarterly number
    /// of days (п. 296.3 ПКУ).
    FilingDays(FilingPeriod),
    /// The form is not filed for these periods while the switch is on (a micro enterprise's interim
    /// statements, п. 2 Порядку № 419); when it is off, the next rule decides.
    NotFiled(NormSwitch),
}

/// Whether a report due on `deadline` is filed inside its own period (the annual declarations of
/// the local taxes, due on 20 February of their year) and not after its end.
pub(crate) fn files_inside(period: &ReportPeriod, deadline: Option<NaiveDate>) -> bool {
    deadline.is_some_and(|d| d <= period.last_day())
}

/// The last day of filing a form for a period ([`FormPackage::deadlines_for`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormDeadline {
    /// The day set by the norm, not moved off a day off.
    pub nominal: NaiveDate,
    /// The last filing day: moved off a day off if the form's rule says so.
    pub submit: NaiveDate,
}

/// A form's Держстат calendar ([`FormPackage::stat_calendar`]).
#[derive(Debug, Clone, Copy)]
pub struct StatCalendarSource {
    /// The row of the form in the calendar.
    pub row: &'static str,
    /// The calendar norm-list of the module that owns the form.
    pub calendar: NormList<StatCalendarRow, NotInForce>,
}

/// A filing rule of a package for some period kinds ([`FormPackage::deadline`]).
#[derive(Debug, Clone)]
pub struct DeadlineRule {
    pub period_kinds: Vec<TaxPeriodKind>,
    pub term: Term,
    /// Who receives the form and under which norm, shown next to the deadline; empty if there is
    /// nothing to add.
    pub note: String,
    /// The deadline moves off a day off to the next working day regardless of the form's format
    /// (Порядок № 419 п. 10 for financial statements also filed to statistics). Otherwise a ДПС
    /// form moves (п. 49.20 ПКУ) and a Держстат form keeps the day on its official form.
    pub moves: bool,
}

/// The day `md` (`ММ-ДД`, the value of `code`) of `year`.
fn month_day(code: &str, md: &str, year: i32) -> engine::Result<NaiveDate> {
    md.trim()
        .split_once('-')
        .and_then(|(m, d)| NaiveDate::from_ymd_opt(year, m.parse().ok()?, d.parse().ok()?))
        .ok_or_else(|| {
            Error::internal(format!(
                "норма «{code}» має значення «{md}» замість дня року ММ-ДД"
            ))
        })
}

/// The day `day` of the month after `last`, capped at its last day.
fn day_of_next_month(last: Period, day: u32) -> Option<NaiveDate> {
    let month = last.next();
    let last_day = month.last_day();
    NaiveDate::from_ymd_opt(month.year(), month.month(), day.min(last_day.day()))
}

/// The result of applying the filing rules to a period: the nominal day (`None` if not filed) and
/// the note.
struct Ruled<'a> {
    nominal: Option<NaiveDate>,
    note: &'a str,
    moves: bool,
}

/// A module's report with its parameters (`{report, params}`): the source of the values of a form
/// or of one of its lines. The client opens it, adding the form's organization and period to
/// `params`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformReportSource")]
pub struct ReportSource {
    pub report: String,
    pub params: Value,
}

impl FormPackage {
    /// A package for the embedded form `code`. Panics if the schema is not embedded: a programming
    /// error that every test of the registering module catches.
    #[expect(
        clippy::panic,
        reason = "the code is a constant of the registering module; the app is built by every test, so a form without its embedded XSD stops the tests, never an accountant"
    )]
    pub fn new(code: &str) -> Self {
        let e = schemas::embedded(code)
            .unwrap_or_else(|| panic!("regforms: немає вбудованої XSD-схеми форми {code}"));
        FormPackage {
            code: code.to_string(),
            format: e.format,
            title: e.title.to_string(),
            norm: String::new(),
            period_kinds: Vec::new(),
            valid_from: None,
            valid_to: None,
            per_document: None,
            monthly_batch: false,
            annexes: Vec::new(),
            linked: Vec::new(),
            fields: BTreeMap::new(),
            tables: BTreeMap::new(),
            graphs: BTreeMap::new(),
            checks: Vec::new(),
            auto_fill: true,
            no_deadline: false,
            source: None,
            keyed_by: Vec::new(),
            keyed_by_document: false,
            params: Vec::new(),
            head_state: None,
            foreign_annexes: Vec::new(),
            deadline_rules: Vec::new(),
            stat_calendar: None,
            pending_editions: Vec::new(),
            payer: None,
            filed_when: Vec::new(),
            own_calendar: false,
            filed_for: None,
            owner: None,
            payments: Vec::new(),
            year_start: None,
        }
    }

    /// The module shows the form's deadlines in its own calendar, so the reporting calendar leaves
    /// it out (see [`FormPackage::own_calendar`]).
    pub fn own_calendar(mut self) -> Self {
        self.own_calendar = true;
        self
    }

    /// The organization files the form only for the periods `rule` keeps (see [`FiledFor`]).
    pub fn filed_for(mut self, rule: FiledFor) -> Self {
        self.filed_for = Some(rule);
        self
    }

    /// Whether `org` files the form for `period` under its module's rule ([`FiledFor`]; without a
    /// rule, every period of its kinds). The rule runs as the module that contributed the form.
    pub fn files_period(
        &self,
        ctx: &engine::ReadCtx<'_>,
        org: &Id,
        period: &ReportPeriod,
    ) -> engine::Result<bool> {
        match (self.filed_for, self.owner) {
            (None, _) => Ok(true),
            (Some(rule), Some(owner)) => owner.run(|| rule(ctx, org, period)),
            (Some(rule), None) => rule(ctx, org, period),
        }
    }

    /// The form declares `tax`, paid by `term` (see [`TaxPayment`]).
    pub fn pays(
        mut self,
        tax: engine::accounting::catalogs::Predefined<engine::kinds::Tax>,
        term: PayTerm,
    ) -> Self {
        self.payments.push(TaxPayment {
            tax,
            term,
            whole_hryvnias: false,
            declared: None,
        });
        self
    }

    /// The form declares `tax` in whole hryvnias, paid by `term`: the VAT return («Усі показники у
    /// податковій звітності проставляються у гривнях без копійок з відповідним округленням за
    /// загальновстановленими правилами», Порядок № 21 розд. III п. 4) and the profit tax return
    /// (its cells are `DGdecimal0`). The reporting calendar rounds each period's accrual as the
    /// return does ([`TaxPayment::whole_hryvnias`]).
    pub fn pays_in_whole_hryvnias(
        mut self,
        tax: engine::accounting::catalogs::Predefined<engine::kinds::Tax>,
        term: PayTerm,
    ) -> Self {
        self.payments.push(TaxPayment {
            tax,
            term,
            whole_hryvnias: true,
            declared: None,
        });
        self
    }

    /// The form declares `tax` in whole hryvnias line by line, paid by `term`: its sum to pay is
    /// made of the rounded lines («Усі показники … у гривнях без копійок», Порядок № 21 розд. III
    /// п. 4 — every indicator), so it may differ from the rounded accrual of the books by a
    /// hryvnia or more (100,50 − 50,40: the return has 101 − 50 = 51, the books 50,10). The payer
    /// pays the sum of the return (п. 57.1 ПКУ): `rule` gives it.
    pub fn pays_as_declared(
        mut self,
        tax: engine::accounting::catalogs::Predefined<engine::kinds::Tax>,
        term: PayTerm,
        rule: DeclaredNet,
    ) -> Self {
        self.payments.push(TaxPayment {
            tax,
            term,
            whole_hryvnias: true,
            declared: Some(rule),
        });
        self
    }

    /// The net the return of `period` declares for `pay` by the rule of its module
    /// ([`DeclaredNet`]); `None`: no rule, or the return does not tell it.
    pub(crate) fn declared_net(
        &self,
        ctx: &engine::ReadCtx<'_>,
        org: &Id,
        period: &ReportPeriod,
        pay: &TaxPayment,
        books: Amount,
    ) -> engine::Result<Option<Amount>> {
        match (pay.declared, self.owner) {
            (None, _) => Ok(None),
            (Some(rule), Some(owner)) => owner.run(|| rule(ctx, org, period, books)),
            (Some(rule), None) => rule(ctx, org, period, books),
        }
    }

    /// The form is one of a pair, for a legal entity (`J…`) or an individual entrepreneur (`F…`):
    /// an organization of the other kind does not file it ([`crate::audience`]).
    pub fn for_payer(mut self, kind: crate::audience::PayerKind) -> Self {
        self.payer = Some(kind);
        self
    }

    /// The organization files the form only if `when` holds for its profile and the tax status of
    /// some reporting period in the year; `reason` says why it does not file ([`crate::audience`]).
    /// With several conditions, all must hold in the same period.
    pub fn filed_when(mut self, when: engine::sections::Visibility, reason: &str) -> Self {
        self.filed_when
            .push(crate::audience::FilingCondition::new(when, reason));
        self
    }

    /// Adds a new edition of the official form whose XSD is not published yet (see
    /// [`PendingEdition`]).
    pub fn pending_edition(mut self, edition: PendingEdition) -> Self {
        self.pending_editions.push(edition);
        self
    }

    /// The warning for a package built with this XSD for a return that is due on a new edition of
    /// the official form whose XSD the ДПС has not published yet: an original («звітна», «звітна
    /// нова») return for a period from the edition's first period on (п. 46.6 ПКУ), or a clarifying
    /// one filed on or after the day the order took effect (п. 50.1 ПКУ). `None` otherwise.
    pub fn pending_edition_notice(
        &self,
        period: &ReportPeriod,
        state: DocState,
        today: NaiveDate,
    ) -> Option<engine::notice::Notice> {
        let e = self
            .pending_editions
            .iter()
            .filter(|e| {
                if state == DocState::Clarifying {
                    today >= e.published
                } else {
                    period.last_day() >= e.first_period.last_day()
                }
            })
            .max_by_key(|e| e.published)?;
        let why = if state == DocState::Clarifying {
            format!(
                "уточнююча декларація подається за формою, чинною на день подання (п. 50.1 ПКУ), тобто за новою — {} набрав чинності {}",
                e.act,
                kernel::format_date_ua(e.published)
            )
        } else {
            // The period of the same kind that ends with the edition's first month; if no such
            // period ends that month (a quarter for an edition from November), the month is named.
            let first = ReportPeriod::ending(period.kind(), e.first_period)
                .map_or_else(|| e.first_period.label_ua(), ReportPeriod::label);
            format!(
                "за {} декларація подається за новою формою — {}, з періоду «{first}» (п. 46.6 ПКУ)",
                period.label(),
                e.act,
            )
        };
        Some(engine::notice::Notice::new(
            crate::rules::RegformsNotice::PendingEdition,
            format!(
                "Бланк форми змінено: {why}. Електронної форми (XSD) нової редакції ДПС ще не опублікувала ({}), тож файл сформовано за {} — версією, яку довідник версій ДПС приймає без кінцевого періоду. {} Перед поданням перевірте в реєстрі електронних форм ДПС, чи не з'явилася нова версія",
                e.checked, self.code, e.changes
            ),
        ))
    }

    /// For the period kinds `kinds`, takes the deadline from `term` (a norm of the module that owns
    /// the form, [`Term`]) instead of the general rule of п. 49.18 ПКУ; `note` says who receives
    /// the form and under which norm (empty: nothing to add). A ДПС form moves the date off a day
    /// off (п. 49.20 ПКУ), a Держстат form keeps the day on its official form. Several rules for a
    /// kind are tried in order; the first that applies decides.
    pub fn deadline(mut self, kinds: &[TaxPeriodKind], term: Term, note: &str) -> Self {
        self.deadline_rules.push(DeadlineRule {
            period_kinds: kinds.to_vec(),
            term,
            note: note.to_string(),
            moves: false,
        });
        self.no_deadline = false;
        self
    }

    /// Sets the Держстат submission calendar of the form (`calendar`, one version per submission
    /// year) and the form's row `row` in it, so the journal shows the same deadline as the module's
    /// report ([`NormCalendar::stat_form_due`]).
    pub fn stat_calendar(
        mut self,
        row: &'static str,
        calendar: NormList<StatCalendarRow, NotInForce>,
    ) -> Self {
        self.stat_calendar = Some(StatCalendarSource { row, calendar });
        self
    }

    /// Like [`FormPackage::deadline`], but the day moves off a day off to the next working day
    /// regardless of the form's format: for financial statements also filed to statistics in the
    /// Держстат format (Порядок № 419 п. 10).
    pub fn deadline_moved(mut self, kinds: &[TaxPeriodKind], term: Term, note: &str) -> Self {
        self = self.deadline(kinds, term, note);
        if let Some(r) = self.deadline_rules.last_mut() {
            r.moves = true;
        }
        self
    }

    /// The package's rules for a period kind, in order.
    fn rules_of(&self, kind: TaxPeriodKind) -> impl Iterator<Item = &DeadlineRule> {
        self.deadline_rules
            .iter()
            .filter(move |r| r.period_kinds.contains(&kind))
    }

    /// Applies the package's filing rules to `period`. `None` means the package has no rule for its
    /// kind (the general rule of п. 49.18 ПКУ applies). If every rule of the kind passes on the
    /// period (a «not filed» switch that is off, with nothing after it), there is no deadline.
    fn ruled<C: engine::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        cal: &NormCalendar,
        period: &ReportPeriod,
    ) -> engine::Result<Option<Ruled<'_>>> {
        let (last, end) = (period.end(), period.last_day());
        for r in self.rules_of(period.kind()) {
            let nominal = match r.term {
                Term::NotFiled(switch) => {
                    if !switch.in_force(ctx, end)? {
                        continue;
                    }
                    None
                }
                Term::DayOfNextMonth(key) => day_of_next_month(last, key.on(ctx, end)?),
                Term::DayOfNextMonthInForce(key) => match key.on(ctx, end)? {
                    Some(day) => day_of_next_month(last, day),
                    None => continue,
                },
                Term::DayOfNextYear(key) => Some(month_day(
                    key.code(),
                    &key.on(ctx, end)?,
                    period.year_of().get() + 1,
                )?),
                Term::DayOfNextYearInForce(key) => match key.on(ctx, end)? {
                    Some(text) => Some(month_day(key.code(), &text, period.year_of().get() + 1)?),
                    None => continue,
                },
                Term::DayOfYear(key) => {
                    let year = period.year_of();
                    Some(month_day(
                        key.code(),
                        &key.on(ctx, year.first_day())?,
                        year.get(),
                    )?)
                }
                Term::DayOfYearInForce(key) => {
                    let year = period.year_of();
                    match key.on(ctx, year.first_day())? {
                        Some(text) => Some(month_day(key.code(), &text, year.get())?),
                        None => continue,
                    }
                }
                Term::FilingDays(fp) => Some(kernel::dates::add_days(
                    end,
                    cal.filing_days(fp, end)?.get(),
                )),
            };
            return Ok(Some(Ruled {
                nominal,
                note: &r.note,
                moves: r.moves,
            }));
        }
        // The kind has rules but none applies to the period: show no deadline rather than the
        // general one, which does not apply to such a form.
        Ok(self.rules_of(period.kind()).next().map(|_| Ruled {
            nominal: None,
            note: "",
            moves: false,
        }))
    }

    /// The deadline note for `period` (who receives the form), if a package rule sets one.
    pub fn deadline_note_for<C: engine::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        cal: &NormCalendar,
        period: &ReportPeriod,
    ) -> engine::Result<Option<String>> {
        Ok(self
            .ruled(ctx, cal, period)?
            .map(|r| r.note)
            .filter(|n| !n.is_empty())
            .map(str::to_string))
    }

    /// The deadline rules of the package as text for the list of forms (`None` without rules
    /// that say anything): one sentence per rule.
    pub fn deadline_text(&self) -> Option<String> {
        let mut seen: Vec<String> = Vec::new();
        for r in &self.deadline_rules {
            if !r.note.is_empty() && !seen.contains(&r.note) {
                seen.push(r.note.clone());
            }
        }
        (!seen.is_empty()).then(|| seen.join(" "))
    }

    /// The day-after-period and «not filed» rules as the client sees them: one [`PeriodDeadline`]
    /// per version of their norms (`validFrom` is the month the version takes effect), oldest
    /// first; a switch version that is off is not shown. A day of the year after a year period
    /// (`ММ-ДД`) is in the `ММ`-th month after December. A day of the period's own year comes from
    /// [`FormPackage::deadline_in_period_on`], and the п. 49.18 days from
    /// [`FormPackage::deadline_days_for`].
    pub fn period_deadlines<C: engine::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
    ) -> engine::Result<Vec<PeriodDeadline>> {
        let mut out = Vec::new();
        for r in &self.deadline_rules {
            let versions = match r.term {
                Term::DayOfNextMonth(key) => key.versions(ctx)?,
                Term::DayOfNextMonthInForce(key) => key.versions(ctx)?,
                Term::DayOfNextYear(key) => key.versions(ctx)?,
                Term::DayOfNextYearInForce(key) => key.versions(ctx)?,
                Term::NotFiled(switch) => switch.versions(ctx)?,
                Term::DayOfYear(_) | Term::DayOfYearInForce(_) | Term::FilingDays(_) => continue,
            };
            for v in versions {
                let value = v.value.trim();
                let bad = || {
                    Error::internal(format!(
                        "норма «{}» з {} має значення «{value}» замість дня",
                        v.code, v.valid_from
                    ))
                };
                let (months_after, day) = match r.term {
                    Term::DayOfNextMonth(_) | Term::DayOfNextMonthInForce(_) => {
                        (1, Some(value.parse::<u32>().map_err(|_| bad())?))
                    }
                    Term::DayOfNextYear(_) | Term::DayOfNextYearInForce(_) => {
                        let (m, d) = value.split_once('-').ok_or_else(bad)?;
                        let m = m.parse::<u32>().map_err(|_| bad())?;
                        (m, Some(d.parse::<u32>().map_err(|_| bad())?))
                    }
                    // A switch that is on means the form is not filed; one that is off is not
                    // shown.
                    Term::NotFiled(_) if value == "1" => (0, None),
                    Term::NotFiled(_)
                    | Term::DayOfYear(_)
                    | Term::DayOfYearInForce(_)
                    | Term::FilingDays(_) => continue,
                };
                out.push(PeriodDeadline {
                    period_kinds: r.period_kinds.clone(),
                    valid_from: Period::of(v.valid_from),
                    months_after,
                    day,
                    note: r.note.clone(),
                });
            }
        }
        out.sort_by_key(|d| d.valid_from);
        Ok(out)
    }

    /// The day of the year of the rule [`Term::DayOfYear`] as `(month, day)`, for the list of
    /// forms. The value is the one in force on the first day of the year of `on`.
    pub fn deadline_in_period_on<C: engine::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        on: NaiveDate,
    ) -> engine::Result<Option<(u32, u32)>> {
        for r in &self.deadline_rules {
            let first = kernel::dates::first_day_of_year(on);
            let text = match r.term {
                Term::DayOfYear(key) => Some((key.code(), key.on(ctx, first)?)),
                Term::DayOfYearInForce(key) => key.on(ctx, first)?.map(|t| (key.code(), t)),
                Term::DayOfNextMonth(_)
                | Term::DayOfNextMonthInForce(_)
                | Term::DayOfNextYear(_)
                | Term::DayOfNextYearInForce(_)
                | Term::FilingDays(_)
                | Term::NotFiled(_) => continue,
            };
            return Ok(match text {
                Some((code, text)) => {
                    let d = month_day(code, &text, on.year())?;
                    Some((d.month(), d.day()))
                }
                // «не діє» on the date: no day of the year
                None => None,
            });
        }
        Ok(None)
    }

    pub fn title(mut self, title: &str) -> Self {
        self.title = title.to_string();
        self
    }

    pub fn norm(mut self, norm: &str) -> Self {
        self.norm = norm.to_string();
        self
    }

    /// The period kinds of a form within a year (a month, a non-cumulative quarter). A year,
    /// half-year or nine months is allowed only with a rule of the year
    /// ([`FormPackage::from_year_start`]).
    pub fn periods(mut self, kinds: &[InYear]) -> Self {
        self.period_kinds = kinds.iter().map(|k| TaxPeriodKind::from(*k)).collect();
        self
    }

    /// The period kinds of an annual form, or one cumulative from 1 January, with how it handles a
    /// year whose books started after 1 January ([`FromYearStart`]): the form does not register
    /// without it.
    pub fn from_year_start(mut self, kinds: &[TaxPeriodKind], rule: impl FromYearStart) -> Self {
        self.period_kinds = kinds.to_vec();
        self.year_start = Some(YearStartRule(std::sync::Arc::new(rule)));
        self
    }

    /// The form applies to reporting periods ending in `from` or later (`kernel::period!(2025, 3)`
    /// is a month checked by the compiler).
    pub fn valid_from(mut self, from: Period) -> Self {
        self.valid_from = Some(from);
        self
    }

    /// The form applies to reporting periods ending in `to` or earlier.
    pub fn valid_to(mut self, to: Period) -> Self {
        self.valid_to = Some(to);
        self
    }

    pub fn per_document(mut self, doc_type: &str) -> Self {
        self.per_document = Some(doc_type.to_string());
        self
    }

    /// The form goes into the monthly ZIP of documents ([`FormPackage::monthly_batch`]).
    pub fn monthly_batch(mut self) -> Self {
        self.monthly_batch = true;
        self
    }

    pub fn annex(mut self, code: &str) -> Self {
        if !self.annexes.iter().any(|a| a == code) {
            self.annexes.push(code.to_string());
        }
        self
    }

    /// An annex from another package's folder (see [`FormPackage::foreign_annexes`]).
    pub fn foreign_annex(mut self, code: &str) -> Self {
        if !self.foreign_annexes.iter().any(|a| a == code) {
            self.foreign_annexes.push(code.to_string());
        }
        self.annex(code)
    }

    /// Writes every file of the package with the state `state` (see [`FormPackage::head_state`]);
    /// the request is numbered as a «звітний» document.
    pub fn head_state(mut self, state: DocState) -> Self {
        self.head_state = Some(state);
        self
    }

    pub fn linked(mut self, code: &str) -> Self {
        if !self.linked.iter().any(|a| a == code) {
            self.linked.push(code.to_string());
        }
        self
    }

    /// Describes a field of the main form.
    pub fn field(self, spec: FieldSpec) -> Self {
        let code = self.code.clone();
        self.field_of(&code, spec)
    }

    /// Describes a field of the form `code` (main or annex).
    pub fn field_of(mut self, code: &str, spec: FieldSpec) -> Self {
        let spec = crate::blank::with_blank_requirement(code, spec);
        let list = self.fields.entry(code.to_string()).or_default();
        list.retain(|s| s.tag != spec.tag);
        list.push(spec);
        self
    }

    /// Describes several fields of the form `code`. An earlier description of a tag is kept, so the
    /// explicit [`FormPackage::field_of`] of a line wins.
    pub fn fields_from(mut self, code: &str, specs: impl IntoIterator<Item = FieldSpec>) -> Self {
        let list = self.fields.entry(code.to_string()).or_default();
        for spec in specs {
            if !list.iter().any(|s| s.tag == spec.tag) {
                list.push(crate::blank::with_blank_requirement(code, spec));
            }
        }
        self
    }

    /// Describes the lines of the form `code` from the module's catalog of lines, the same table
    /// that the computation, the document and the print form of the declaration use (`rows`: the
    /// typed line code and its name, in the order of the official form), with the XSD tags of each
    /// line (`tag_of`: one tag, or one per column). A line with no tag in the XML gets no
    /// description. An earlier description of a tag is kept, as in [`FormPackage::fields_from`].
    pub fn lines_from<F, I>(
        self,
        code: &str,
        rows: &[(kernel::FormLine<F>, &str)],
        tag_of: impl Fn(&kernel::FormLine<F>) -> I,
    ) -> Self
    where
        F: kernel::Form,
        I: IntoIterator<Item = LineTag>,
    {
        let specs: Vec<FieldSpec> = rows
            .iter()
            .flat_map(|(line, label)| {
                tag_of(line).into_iter().map(move |t| {
                    let spec = FieldSpec::at(&t.tag, line, label);
                    match &t.graph {
                        Some(g) => spec.graph(g),
                        None => spec,
                    }
                })
            })
            .collect();
        self.fields_from(code, specs)
    }

    /// Names the line columns of the form `code`: `(code of the graph, name)` pairs in the order of
    /// the official form.
    pub fn graphs(mut self, code: &str, graphs: &[(&str, &str)]) -> Self {
        let list = self.graphs.entry(code.to_string()).or_default();
        for (g, label) in graphs {
            list.retain(|x| x.code != *g);
            list.push(GraphSpec {
                code: (*g).to_string(),
                label: (*label).to_string(),
            });
        }
        self
    }

    /// A table of the main form.
    pub fn table(self, table: TableSpec) -> Self {
        let code = self.code.clone();
        self.table_of(&code, table)
    }

    /// A table of the form `code`: its columns become the descriptions of their tags.
    pub fn table_of(mut self, code: &str, mut table: TableSpec) -> Self {
        let specs = std::mem::take(&mut table.specs);
        self.tables.entry(code.to_string()).or_default().push(table);
        specs
            .into_iter()
            .fold(self, |p, spec| p.field_of(code, spec))
    }

    /// The tables of the form `code`.
    pub fn tables_of(&self, code: &str) -> &[TableSpec] {
        match self.tables.get(code) {
            Some(t) => t,
            None => &[],
        }
    }

    /// The named line columns of the form `code`.
    pub fn graphs_of(&self, code: &str) -> &[GraphSpec] {
        match self.graphs.get(code) {
            Some(g) => g,
            None => &[],
        }
    }

    pub fn check(mut self, check: Check) -> Self {
        self.checks.push(check);
        self
    }

    pub fn without_auto_fill(mut self) -> Self {
        self.auto_fill = false;
        self
    }

    /// The form has no filing deadline counted from a reporting period.
    pub fn no_deadline(mut self) -> Self {
        self.no_deadline = true;
        self.deadline_rules.clear();
        self
    }

    /// Request parameters (`params.<name>`) that make up the submission key: documents with
    /// different keys for the same period are numbered and checked against the journal (п. 50.1
    /// ПКУ) independently, and each key gets its own `C_DOC_CNT`.
    pub fn keyed_by(mut self, params: &[&str]) -> Self {
        self.keyed_by = params.iter().map(|p| p.to_string()).collect();
        self
    }

    /// The source document is part of the submission key ([`FormPackage::keyed_by_document`]).
    pub fn keyed_by_document(mut self) -> Self {
        self.keyed_by_document = true;
        self
    }

    /// The submission key of a request for the document `doc_id`: [`FormPackage::submission_key`]
    /// with the document first for a package [`FormPackage::keyed_by_document`]; `None` for a
    /// package without a key.
    pub fn submission_key_of(
        &self,
        params: &Map<String, Value>,
        doc_id: Option<&Id>,
    ) -> Option<String> {
        let doc = self
            .keyed_by_document
            .then(|| doc_id.map(|d| format!("doc:{d}")))
            .flatten();
        match (doc, self.submission_key(params)) {
            (Some(d), Some(k)) => Some(format!("{d}|{k}")),
            (Some(d), None) => Some(d),
            (None, k) => k,
        }
    }

    /// A parameter of the request shown by the client next to the period (`params.<name>`).
    pub fn param(mut self, field: engine::FieldMeta) -> Self {
        self.params.push(field);
        self
    }

    /// The submission key of a request: the values of the [`FormPackage::keyed_by`] parameters
    /// joined by `|`; `None` for a package without a key.
    pub fn submission_key(&self, params: &Map<String, Value>) -> Option<String> {
        if self.keyed_by.is_empty() {
            return None;
        }
        let part = |name: &String| match params.get(name) {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(s)) => s.trim().to_string(),
            Some(v) => v.to_string(),
        };
        Some(self.keyed_by.iter().map(part).collect::<Vec<_>>().join("|"))
    }

    /// The module report the values of the form come from.
    pub fn source(mut self, report: &str, params: Value) -> Self {
        self.source = Some(ReportSource {
            report: report.to_string(),
            params,
        });
        self
    }

    /// Calendar days to file the form after a period of `kind` ending on `end`, or `None` if the
    /// form has no such deadline. These are the day counts of п. 49.18 ПКУ: the core norms
    /// `tax_filing_days_month` (a month), `tax_filing_days_quarter` (a quarter, a half-year, nine
    /// months — п. 49.19) and `tax_filing_days_year` (a year) in force on `end`, for the period
    /// kind or for the filing period a package rule names ([`Term::FilingDays`]). A kind with any
    /// other package rule has no such number.
    pub fn deadline_days_for(
        &self,
        cal: &NormCalendar,
        kind: TaxPeriodKind,
        end: NaiveDate,
    ) -> engine::Result<Option<u32>> {
        if self.no_deadline || self.per_document.is_some() {
            return Ok(None);
        }
        let period = match self.rules_of(kind).next().map(|r| r.term) {
            Some(Term::FilingDays(fp)) => fp,
            Some(_) => return Ok(None),
            None => match kind {
                TaxPeriodKind::Month => FilingPeriod::Month,
                TaxPeriodKind::Quarter | TaxPeriodKind::HalfYear | TaxPeriodKind::NineMonths => {
                    FilingPeriod::Quarter
                }
                TaxPeriodKind::Year => FilingPeriod::Year,
            },
        };
        let days = cal.filing_days(period, end)?.get();
        u32::try_from(days)
            .map(Some)
            .map_err(|_| engine::Error::internal(format!("строк подання {days} днів поза межами")))
    }

    /// The last day to file the form for `period`: set by the package's rules ([`Term`]: a norm of
    /// the module that owns the form), otherwise by п. 49.18 ПКУ: 20 calendar days after a month,
    /// 40 days after a quarter, a half-year or nine months, 60 days after a year (core norms). A
    /// ДПС form whose deadline falls on a day off moves to the next working day (п. 49.20 ПКУ). A
    /// statistical form states its own day on the official form («не пізніше 7-го числа …»), and
    /// module reports show it as is unless a rule moves it ([`FormPackage::deadline_moved`]).
    /// `None` for document-based forms (a tax invoice is registered by the deadlines of п. 201.10
    /// and п. 89 підрозд. 2 розд. XX ПКУ, which the module that makes it counts from the document
    /// date) and for a period the form is not filed for.
    pub fn deadline_for<C: engine::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        cal: &NormCalendar,
        period: &ReportPeriod,
    ) -> engine::Result<Option<NaiveDate>> {
        Ok(self.deadlines_for(ctx, cal, period)?.map(|d| d.submit))
    }

    /// The last filing day of [`FormPackage::deadline_for`] together with the day before it was
    /// moved off a day off (`nominal`): the payment days of п. 57.1 ПКУ are counted from one or the
    /// other ([`PayTerm::AfterFiling`]).
    pub fn deadlines_for<C: engine::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        cal: &NormCalendar,
        period: &ReportPeriod,
    ) -> engine::Result<Option<FormDeadline>> {
        if self.no_deadline || self.per_document.is_some() {
            return Ok(None);
        }
        let (nominal, moves) = match self.ruled(ctx, cal, period)? {
            Some(r) => (r.nominal, r.moves),
            None => (
                self.deadline_days_for(cal, period.kind(), period.last_day())?
                    .map(|days| kernel::dates::add_days(period.last_day(), i64::from(days))),
                false,
            ),
        };
        let Some(d) = nominal else {
            return Ok(None);
        };
        let submit = if self.format == XmlFormat::Dps || moves {
            cal.next_working_day(d)
        } else {
            // A Держстат form takes the date from its calendar, otherwise the day on the official
            // form moved to the next working day (the rule that module reports follow).
            let (row, rows) = match self.stat_calendar {
                Some(s) => (
                    s.row,
                    s.calendar
                        .version(ctx, Period::of(d).first_day())?
                        .map(|(rows, _)| rows),
                ),
                None => ("", None),
            };
            cal.stat_form_due(d, row, rows.as_deref()).0
        };
        Ok(Some(FormDeadline { nominal: d, submit }))
    }

    /// The first day the report for `period` can be filed on: its last day — a report is filed
    /// for a period that has ended (п. 49.18 ПКУ: the days «що настають за останнім календарним
    /// днем звітного (податкового) періоду»); 1 January for an annual declaration of a local tax,
    /// computed «станом на 1 січня» and filed «не пізніше 20 лютого поточного року» (п. 286.2,
    /// пп. 266.7.5, 267.6.4 ПКУ — [`Term::DayOfYear`], a last day inside the period). `None` for a
    /// form made for a document (a tax invoice, a hiring notice): it is filed on an event and not
    /// for a period.
    pub fn first_filing_day<C: engine::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        cal: &NormCalendar,
        period: &ReportPeriod,
    ) -> engine::Result<Option<NaiveDate>> {
        if self.per_document.is_some() {
            return Ok(None);
        }
        let deadline = self.deadlines_for(ctx, cal, period)?.map(|d| d.nominal);
        Ok(Some(if files_inside(period, deadline) {
            period.first_day()
        } else {
            period.last_day()
        }))
    }

    /// Field descriptions of the form `code`.
    pub fn specs(&self, code: &str) -> &[FieldSpec] {
        // saturate: a form without field descriptions has none to show
        self.fields.get(code).map(Vec::as_slice).unwrap_or_default()
    }

    /// Problems in the package definition (an unknown annex schema, the syntax of a control, a
    /// described field that the XSD does not have). Module tests call it; the check of the
    /// extension point `RegForms` logs the problems, and the build reports them.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.keyed_by_document && self.per_document.is_none() {
            out.push(format!(
                "{}: keyed_by_document без per_document — документа в запиті немає",
                self.code
            ));
        }
        let main = schemas::embedded(&self.code);
        for a in &self.annexes {
            match schemas::embedded(a) {
                None => out.push(format!("додаток {a}: немає XSD")),
                Some(e)
                    if Some(e.package) != main.map(|m| m.package)
                        && !self.foreign_annexes.contains(a) =>
                {
                    out.push(format!("додаток {a} не з пакета {}", self.code));
                }
                _ => {}
            }
        }
        for c in &self.checks {
            if let Some(e) = c.syntax_error() {
                out.push(format!("контроль «{}»: {e}", c.expr));
            }
        }
        for (code, specs) in &self.fields {
            match schemas::schema(code) {
                Ok(s) => {
                    for spec in specs {
                        if !crate::document::has_body_tag(&s, &spec.tag) {
                            out.push(format!(
                                "опис поля {code}.{}: такого поля немає в XSD",
                                spec.tag
                            ));
                        }
                    }
                }
                Err(e) => out.push(e.to_string()),
            }
        }
        out.extend(crate::blank::description_problems(self));
        // An annual form has to say how it handles a year whose books started after 1 January
        let yearly = self.cumulative()
            || self
                .period_kinds
                .iter()
                .any(|k| crate::year_start::from_year_start(*k));
        match (&self.year_start, yearly) {
            (None, true) => out.push(
                "форма року (наростаючим підсумком з початку року) без рішення «облік не з 1 січня»: зареєструйте її з цим рішенням".into(),
            ),
            (Some(_), false) => out.push(
                "рішення «облік не з 1 січня» у форми без періоду з початку року (рік, півріччя, 9 місяців)".into(),
            ),
            _ => {}
        }
        if self.period_kinds.is_empty() {
            out.push("не задано видів періоду".into());
        }
        if self.format == XmlFormat::Derzhstat {
            // The deadlines of п. 49.18 ПКУ do not apply to statistics: the form sets its own
            // («Термін подання» on the official form).
            if self.deadline_rules.is_empty() && !self.no_deadline {
                out.push("форма Держстату: не задано строк подання".into());
            }
            // «Кожний документ звітності є файлом, що містить інформацію лише щодо одного
            // звіту» (п. 1 формату Держстату): no annexes, no LINKED_DOCS
            if !self.annexes.is_empty() || !self.linked.is_empty() {
                out.push(
                    "форма Держстату подається одним файлом: додатків і пов'язаних форм немає"
                        .into(),
                );
            }
        }
        out
    }

    /// The form is cumulative from the start of the year. Besides the quarter it is filed for the
    /// half-year or nine months, so its only quarter is the first one (PERIOD_TYPE 2, PERIOD_MONTH
    /// 3), and the second, third and fourth are the half-year, nine months and the year: the
    /// interim financial statements (НП(С)БО 1 розд. I, Закон № 996-XIV ст. 13 ч. 1: «за
    /// результатами першого кварталу, першого півріччя, дев'яти місяців»), the profit tax return
    /// (п. 137.4 ПКУ) and the single tax return (п. 296.3 ПКУ).
    pub fn cumulative(&self) -> bool {
        self.period_kinds
            .iter()
            .any(|k| matches!(k, TaxPeriodKind::HalfYear | TaxPeriodKind::NineMonths))
    }

    /// Whether the form applies to `period`; the error says why it does not.
    pub fn applies_to(&self, period: &ReportPeriod) -> Result<(), String> {
        if !self.period_kinds.contains(&period.kind()) {
            let kinds: Vec<&str> = self.period_kinds.iter().map(|k| k.label()).collect();
            return Err(format!(
                "Форма {} подається за період: {}; обрано {}",
                self.code,
                kinds.join(", "),
                period.kind().label()
            ));
        }
        if self.cumulative()
            && let Some(quarter @ 2..=4) = period.quarter_number()
        {
            let instead = match quarter {
                2 => "півріччя",
                3 => "9 місяців",
                _ => "рік",
            };
            return Err(format!(
                "Форма {} складається наростаючим підсумком з початку року: за {} оберіть «{instead}» (I квартал, півріччя, 9 місяців, рік)",
                self.code,
                period.label()
            ));
        }
        let last = period.end();
        if let Some(from) = self.valid_from
            && last < from
        {
            return Err(format!(
                "Форма {} застосовується до звітних періодів, починаючи з періоду «{}»; за {} подається попередня версія форми",
                self.code,
                from.label_ua(),
                period.label()
            ));
        }
        if let Some(to) = self.valid_to
            && last > to
        {
            return Err(format!(
                "Форма {} застосовується до звітних періодів не пізніше періоду «{}»; за {} діє нова версія форми",
                self.code,
                to.label_ua(),
                period.label()
            ));
        }
        Ok(())
    }
}

/// What the fill function gets.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformFillRequest")]
pub struct FillRequest {
    pub org: Id,
    pub form: String,
    pub period: ReportPeriod,
    pub state: DocState,
    /// Source document of a per-document form.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_id: Option<Id>,
    /// Extra parameters of the form, passed through from the client.
    pub params: Map<String, Value>,
    pub taxpayer: Taxpayer,
    /// Date of filling (`D_FILL`, today).
    pub today: NaiveDate,
    /// The 1-based number of this document among the form's documents for the same period in the
    /// journal, excluding rejected ones (`HNUM` of J0500111). For a keyed package it counts the
    /// documents with the same key.
    pub sequence: u32,
    /// The submission key of a keyed package ([`FormPackage::keyed_by`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub submission_key: Option<String>,
    /// The last filed (not rejected) document with the same key, with its values: the source of the
    /// «за даними раніше поданої декларації» lines of a clarifying declaration. Only keyed packages
    /// get it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<crate::previous::PreviousFiling>,
    /// The main form of the package that this form is filled for as a linked form (`LINKED_DOCS`:
    /// the financial statements filed with the profit tax return, п. 46.2 ПКУ); `None` if it is
    /// filed on its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linked_to: Option<String>,
}

/// A finding of a rule of integrity at the gate of the filing ([`Filled::filing`]): made only of an
/// `engine::invariants::Filing`, with the rule code.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RuleFinding {
    /// The code of the rule (`payroll.reports_match_ledger`).
    pub code: &'static str,
    pub message: String,
    /// The rule's outcome blocks the filing.
    pub blocks: bool,
}

/// What the fill function returns: the main document and its annexes.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformFilled")]
pub struct Filled {
    pub main: FormData,
    pub annexes: Vec<FormData>,
    /// Catalog notices: each becomes a remark of the package with its code, according to its kind
    /// ([`crate::Issue::notice`]): an error blocks the export, a notice to confirm requires
    /// `confirmed: true`, and the rest are warnings.
    #[serde(skip)]
    #[schemars(skip)]
    pub notices: Vec<engine::notice::Notice>,
    /// Findings of integrity rules at the filing gate ([`Filled::filing`]): each becomes a remark
    /// of the package with the rule's code. A blocking one rejects the export as a data error.
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) findings: Vec<RuleFinding>,
    /// The linked forms filed in this package; if absent, all of them.
    // The profit tax return links J0901107 for a small enterprise, J0901205 for a micro one,
    // J0900108 + J0900207 for full statements (п. 46.2 ПКУ).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linked: Option<Vec<String>>,
    /// The tax office filed to when it is not that of the organization card (п. 286.2 ПКУ).
    // Local taxes go to the tax office of the territorial community where the object is (п. 286.2,
    // пп. 266.7.5 ПКУ). It provides `C_REG`, `C_RAJ`, `C_STI_ORIG`, `HSTI` and both office codes in
    // the file name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recipient: Option<TaxOffice>,
    /// Problems that block the export, as `(field, message)`; an empty `field` means the whole
    /// document.
    // The package is still built for preview. `field` is a data path such as `community.taxOffice`;
    // an example of a whole-document problem is a VAT return that does not add up.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<(String, String)>,
    /// The filing deadline when the law sets one other than that of the period kind.
    // `FormPackage::deadline_for`: the profit tax return of a Дія Сіті resident after the loss of
    // the status is annual (60 days, пп. 137.10.8 «б», 49.18.3 ПКУ) although its period ends with
    // a quarter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deadline: Option<NaiveDate>,
    /// This document has no filing deadline at all, regardless of the package (a micro enterprise's
    /// interim statements, Порядок № 419 п. 2 абз. 16).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_deadline: bool,
    /// Who receives the document and under which norm, shown next to the deadline instead of the
    /// package rule's note ([`FormPackage::deadline_note_for`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deadline_note: Option<String>,
}

impl Filled {
    /// The filled main document: [`FormData`] or a structure of one form
    /// ([`crate::forms`], `FormData::from`).
    pub fn new(main: impl Into<FormData>) -> Self {
        Filled {
            main: main.into(),
            annexes: Vec::new(),
            notices: Vec::new(),
            findings: Vec::new(),
            linked: None,
            recipient: None,
            errors: Vec::new(),
            deadline: None,
            no_deadline: false,
            deadline_note: None,
        }
    }

    /// The note shown next to the deadline of this document.
    pub fn deadline_note(mut self, note: impl Into<String>) -> Self {
        self.deadline_note = Some(note.into());
        self
    }

    /// This document has no filing deadline; `note` explains why.
    pub fn without_deadline(mut self, note: impl Into<String>) -> Self {
        self.no_deadline = true;
        self.deadline = None;
        self.deadline_note = Some(note.into());
        self
    }

    /// This document's filing deadline, which replaces that of the period kind (the module has
    /// already moved it off a day off, п. 49.20 ПКУ).
    pub fn deadline(mut self, day: NaiveDate) -> Self {
        self.deadline = Some(day);
        self
    }

    /// Files the package to `office` instead of the office set on the organization card.
    pub fn recipient(mut self, office: TaxOffice) -> Self {
        self.recipient = Some(office);
        self
    }

    /// A problem of the data at `field` (a data path, e.g. `community.taxOffice`).
    pub fn error(mut self, field: &str, message: impl Into<String>) -> Self {
        self.errors.push((field.to_string(), message.into()));
        self
    }

    /// Files only these of the package's linked forms with this document.
    pub fn linked(mut self, codes: &[&str]) -> Self {
        self.linked = Some(codes.iter().map(|c| c.to_string()).collect());
        self
    }

    /// An annex: [`FormData`] or a structure of one form ([`crate::forms`]).
    pub fn annex(mut self, data: impl Into<FormData>) -> Self {
        self.annexes.push(data.into());
        self
    }

    /// The findings of a rule of integrity at the gate of the filing (`FormLine::filing`), with
    /// the code of the rule ([`Filled::findings`]).
    pub fn filing(mut self, f: engine::invariants::Filing) -> Self {
        let (code, errors, warnings) = f.into_parts();
        for (texts, blocks) in [(errors, true), (warnings, false)] {
            self.findings
                .extend(texts.into_iter().map(|message| RuleFinding {
                    code,
                    message,
                    blocks,
                }));
        }
        self
    }

    /// Adds a catalog notice ([`Filled::notices`]).
    pub fn notice(mut self, n: engine::notice::Notice) -> Self {
        self.notices.push(n);
        self
    }

    /// Adds a problem of the whole document that blocks the export (no data path).
    pub fn error_text(mut self, text: impl Into<String>) -> Self {
        self.errors.push((String::new(), text.into()));
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_document_keyed_package_keys_every_source_document() {
        let params = Map::new();
        let a = Id::new();
        let b = Id::new();
        let plain = FormPackage::new("J3001005").per_document("hr.hire");
        assert_eq!(plain.submission_key_of(&params, Some(&a)), None);
        let keyed = plain.clone().keyed_by_document();
        let ka = keyed.submission_key_of(&params, Some(&a));
        assert_eq!(ka, Some(format!("doc:{a}")));
        assert_ne!(ka, keyed.submission_key_of(&params, Some(&b)));
        assert!(
            keyed
                .problems()
                .iter()
                .all(|p| !p.contains("keyed_by_document"))
        );
        // With the parameters of a keyed package: the document first.
        let both = FormPackage::new("J0602008")
            .per_document("x")
            .keyed_by(&["community"])
            .keyed_by_document();
        let p = json!({"community": "UA1"});
        assert_eq!(
            both.submission_key_of(p.as_object().unwrap(), Some(&a)),
            Some(format!("doc:{a}|UA1"))
        );
        // A key by the document needs the document.
        let wrong = FormPackage::new("J3001005").keyed_by_document();
        assert!(
            wrong
                .problems()
                .iter()
                .any(|p| p.contains("keyed_by_document"))
        );
    }

    #[test]
    fn a_pending_edition_warns_from_its_first_period_and_a_clarifying_return_from_publication() {
        let d = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let pkg = FormPackage::new("J0302006").pending_edition(PendingEdition {
            act: "наказ № 300".into(),
            published: d(2026, 7, 10),
            first_period: Period::new(2026, 12).unwrap(),
            changes: "Зміни.".into(),
            checked: "перевірено".into(),
        });
        let year = kernel::Year::new(2026).unwrap();
        let q3 = ReportPeriod::quarter(year, 3).unwrap();
        let q4 = ReportPeriod::quarter(year, 4).unwrap();
        let today = d(2027, 1, 15);
        assert_eq!(
            pkg.pending_edition_notice(&q3, DocState::Original, today),
            None
        );
        let n = pkg
            .pending_edition_notice(&q4, DocState::Original, today)
            .unwrap();
        assert_eq!(n.code(), "regforms.pending_edition");
        let w = n.message();
        assert!(
            w.contains("п. 46.6 ПКУ") && w.contains("за J0302006"),
            "{w}"
        );
        assert!(
            pkg.pending_edition_notice(&q4, DocState::New, today)
                .is_some()
        );
        // A clarifying return for the III quarter uses the form in force on the day of filing.
        let n = pkg
            .pending_edition_notice(&q3, DocState::Clarifying, today)
            .unwrap();
        let w = n.message();
        assert!(w.contains("п. 50.1 ПКУ"), "{w}");
        assert_eq!(
            pkg.pending_edition_notice(&q3, DocState::Clarifying, d(2026, 7, 9)),
            None
        );
        assert_eq!(
            FormPackage::new("J0302006").pending_edition_notice(&q4, DocState::Original, today),
            None
        );
    }
}
