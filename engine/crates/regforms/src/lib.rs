//! Regulated forms: generation and validation of XSD-conformant XML for the ДПС and Derzhstat,
//! shared by the modules.
//!
//! The crate covers the file formats, the forms engine and a pure-Rust XSD validator. It does no
//! rounding of its own.
//!
//! * [`xsd`]: validates the XSD subset used by the DPS schemas, with messages for accountants;
//! * [`schemas`]: the official schemas of `engine/crates/regforms/xsd`, embedded;
//! * [`document`]: form data, `DECLARHEAD`, serializer in XSD order (one line, windows-1251);
//! * [`forms`]: the form structures generated from the XSD at build time (`build.rs`);
//! * [`format`]: the two formats: the DPS (наказ № 729) and Derzhstat (дод. 2 до наказу № 3);
//! * [`filename`]: 43-position file names (наказ № 729);
//! * [`derzhstat`]: 37-position file names and КАТОТТГ territory codes of Derzhstat;
//! * [`package`]: [`FormPackage`], what a module contributes to the extension point [`RegForms`]
//!   ([`registry::form`]);
//! * [`audience`]: who files a form ([`PayerKind`], [`FormPackage::filed_when`]) and which tab
//!   shows it ([`FormAreas`]), declared by the module that registers the form;
//! * [`assemble`]: numbering, `LINKED_DOCS`, XSD validation and the controls of a package;
//! * [`journal`]: the journal of submissions `tax_submissions` and its counters;
//! * `demo`: the reports of the demo templates, filed on time (the marks «подано»);
//! * [`batch`]: the forms of a month's documents in one ZIP (M.E.Doc);
//! * [`rounding`]: `round_uah`, `to_units` for modules;
//! * [`access`]: the kind `regform` in the permission catalog and its section bricks;
//! * [`usecases`]: JSON-RPC methods `regforms.*`.
#![forbid(unsafe_code)]
#![deny(clippy::fn_params_excessive_bools, clippy::struct_excessive_bools)]
#![deny(clippy::float_arithmetic)]
#![cfg_attr(
    test,
    allow(
        clippy::as_conversions,
        clippy::wildcard_enum_match_arm,
        clippy::string_slice,
        clippy::let_underscore_must_use,
        reason = "the `#[cfg(test)]` modules: the rules guard the production code, which \
                  the build without `test` checks; clippy.toml exempts unwrap/expect/panic there"
    )
)]

pub mod access;
pub mod api;
pub mod assemble;
pub mod audience;
pub mod autofill;
pub mod batch;
pub mod blank;
pub mod calendar;
pub mod checks;
pub mod cp1251;
mod demo;
pub mod derzhstat;
pub mod document;
pub mod filed;
pub mod filename;
pub mod filing;
pub mod format;
pub mod forms;
pub mod journal;
pub mod package;
pub mod period;
pub mod presented;
pub mod previous;
pub mod registry;
pub mod review;
pub mod rounding;
pub mod rules;
pub mod schemas;
pub mod service;
pub mod tax_office;
pub mod taxpayer;
pub mod usecases;
pub mod values;
pub mod xml;
pub mod xsd;
pub mod year_start;
pub mod zip;

use engine::app::{CoreBuilder, Menu};
use engine::{Module, ModuleBuilder, ModuleId, PlatformModule, ProcessorMeta};

pub use assemble::{Assembled, BuiltFile, Role};
pub use audience::{FormArea, PayerKind};
pub use blank::{GraphSpec, LineTag, SectionRule, SectionSpec, TableSpec};
pub use checks::Check;
pub use document::{DocState, FieldSpec, FormData, Issue, IssueSource, Place, Required, Severity};
pub use engine::year_frame::PreStart;
pub use format::XmlFormat;
pub use kernel::TaxPeriodKind;
pub use package::{
    DeadlineRule, DeclaredNet, FiledFor, FillRequest, Filled, FormDeadline, FormPackage, PayTerm,
    PendingEdition, PeriodDeadline, ReportSource, TaxPayment, Term,
};
pub use period::ReportPeriod;
pub use previous::{PreviousFiling, PreviousForm};
pub use registry::{FormAreas, FormDecl, RegForms, RegisteredForm};
pub use rounding::{round_amount_uah, round_uah, to_thousands, to_units};
pub use taxpayer::Taxpayer;
pub use values::{FieldType, FieldValue};
pub use year_start::{FromYearStart, InYear, WarnedByFill};

/// The regulated reports module: the journal of submissions, the `regforms.*` methods and the
/// screen of all forms in «Звітність». The modules that compute the forms register them (the
/// extension point [`RegForms`]) and place screens for their forms in their own sections
/// ([`screen`]).
pub struct RegformsModule;

/// The code of the module (its manifest).
pub const MODULE: &str = "regforms";

/// The code of the all-forms screen in «Звітність» (`reporting` + `.regforms` of [`screen_of`]). It
/// is the section's «Створити» action, and the subject and target of the statements module's
/// «Вивантажено без квитанції» signal.
pub const ALL_FORMS_SCREEN: &str = "reporting.regforms";

/// Whether the application has the journal of submissions, that is, `regforms` is among the
/// platform crates of the composition root ([`engine::App::platform_modules`]). A module that reads
/// the journal calls this and never looks the module up by code in the list of modules.
pub fn in_app(app: &engine::App) -> bool {
    app.platform_modules().iter().any(|m| m == MODULE)
}

/// The object kinds of the regulated reports in the change journal and the change feed: the
/// manifest names them (`engine::Manifest::audit_entities`), the writer accepts them
/// (`WriteCtx::notify`), and the journal filter and `audit.kind.list` list them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum RegformsEntity {
    /// The submissions and the calendar of the regulated reports of an organization.
    #[value(code = "REGFORMS", label = "Регламентована звітність")]
    Regforms,
}
engine::audit_entities!(RegformsEntity);

impl Module for RegformsModule {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new(MODULE, "Регламентована звітність")
            .audit_entities::<RegformsEntity>()
            // The forms themselves say whom they are for (`PayerKind`, `filed_when`).
            .applies_to_all("звітує до ДПС кожна організація")
            .version(env!("CARGO_PKG_VERSION"))
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.migrations(journal::MIGRATIONS);
        m.tables(journal::TABLES);
        m.notices::<rules::RegformsNotice>();
        usecases::register(m);
        // The demo accountant files the reports of every seeded month on time ([`demo`]).
        demo::register(m);
        // The screen of all forms in «Звітність»; a module that files forms places the screen
        // of its own forms in its section ([`screen`]).
        m.menu(Menu::processor(screen_of("reporting", 5, None)));
        // The statements module owns «Вивантажено без квитанції» of «Звітність»
        // (`mod_statements::review::receipts`), because this crate reads no settings
        // (`settings-scope`). The first «Створити» action of the «Звітність» workplace is every
        // form for ДПС.
        m.menu(Menu::action(
            engine::sections::Action::processor(
                ALL_FORMS_SCREEN,
                engine::sections::Section::Reporting,
                10,
            )
            .hint("декларації й звіти для ДПС: XML, перевірка, журнал подань"),
        ));
        // The reporting calendar has no separate section: it is a screen in «Звітність» (third on
        // its «Створити» card, after the financial statements) and provides the deadlines of the
        // «Потребує уваги» panel and their group.
        m.menu(Menu::processor(
            ProcessorMeta::new(
                calendar::SCREEN,
                "Календар звітності: строки звітів і податків",
                "reporting",
                6,
            )
            .group("regulatory")
            .route("/regforms/calendar")
            .method("regforms.calendar.list")
            .hint("Що подати й сплатити цього й наступного місяця і що прострочено: стан звітів, суми податків"),
        ));
        m.menu(Menu::action(
            engine::sections::Action::processor(
                calendar::SCREEN,
                engine::sections::Section::Reporting,
                25,
            )
            .hint("строки звітів і податків цього й наступного місяця, прострочене")
            // A single tax payer uses the tax calendar of its module.
            .visible(engine::Visibility::legal_entity()),
        ));
    }
}

impl PlatformModule for RegformsModule {
    /// Extension points for the forms and their tabs, and for how long an unfiled report stays in
    /// the reporting calendar ([`calendar::OverdueReports`]).
    fn register_core(&self, c: &mut CoreBuilder<'_>) {
        c.point::<RegForms>()
            .point::<FormAreas>()
            .point::<calendar::OverdueReports>()
            .point::<filing::FiledDocuments>();
        // Forms are objects in the permission catalog.
        c.access_kind(&access::REGFORM);
        // «Перевірка обліку»: the form controls, run on request through a platform adapter. An
        // error in a form blocks its export, and the remark says so.
        c.review_adapter(review::RegformControls);
        // The journal of filed declarations is this crate's table: its functions run as `regforms`,
        // whoever calls them (for the module table guard).
        journal::set_scope(c.table_scope());
    }
}

/// The «Регламентована звітність (XML для ДПС)» screen for the forms of `module` in its `section`.
/// The module adds it to its own menu,
/// `m.menu(Menu::processor(regforms::screen(m.id(), "vat", 90)))`, and owns it. The route opens the
/// `regforms.form.list` list filtered by module (`/regforms?module=<code>`).
pub fn screen(module: ModuleId, section: &str, order: u32) -> ProcessorMeta {
    screen_of(section, order, Some(module.as_str()))
}

/// The screen for the forms of `module` (all forms if there is none) in `section`.
fn screen_of(section: &str, order: u32, module: Option<&str>) -> ProcessorMeta {
    let route = match module {
        Some(m) => format!("/regforms?module={m}"),
        None => "/regforms".to_string(),
    };
    ProcessorMeta::new(
        &format!("{section}.regforms"),
        "Регламентована звітність (XML для ДПС)",
        section,
        order,
    )
    .group("regulatory")
    .route(&route)
    .method("regforms.form.list")
    .hint("Сформувати, перевірити й завантажити XML для ДПС, журнал подань")
}
