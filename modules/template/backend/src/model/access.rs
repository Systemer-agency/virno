//! The module's permissions: one example of everything a module declares about access, next to the
//! code it concerns.
//!
//! **What the module gets automatically**, with nothing written for it: each object it registers
//! adds its permissions to the build's permission catalog
//! (`document:template.operation:READ … PRINT`, `catalog:template.item:CHOOSE … PRINT`,
//! `report:template.statement:RUN`), and its menu placements (`sections.rs`) put them into the
//! bricks of its section: `template_view` (`READ`, `PRINT`, `RUN`) and `template_work` (every
//! action). So every role that takes every section («Головний бухгалтер», «Керівник») sees the acts
//! and the storage places without a single line here.
//!
//! **What it declares** (each item below is an example a new module copies):
//!
//! | What | Here | Why in this module |
//! |---|---|---|
//! | a closed object | `reports/mod.rs`: `m.report(TemplateStatement).restricted()` and [`STATEMENT_TO_GL_REPORTS`] | the statement of the off-balance sub-account 023 is a register of the books, so it belongs with the general ledger reports, not with the section |
//! | a special permission | [`TERM_REMINDERS`] | the storage term reminders are not a menu object (they appear on the dashboard and in the API) |
//! | its own brick | [`CUSTODY`] | a custodian's work: the places, the acts, the statement, the reminders |
//! | its own seed role | [`CUSTODIAN`] | «Зберігач цінностей»: its brick and the view of «Склад» |
//! | its part of a core section | [`CUSTODY_TO_INVENTORY_VIEW`], [`CUSTODY_TO_INVENTORY_WORK`] | the stored valuables lie in the warehouses, so whoever views or works in «Склад» does the same with the acts and the places |
//! | its part of a core role | [`REMINDERS_TO_INVENTORY_ACCOUNTANT`] | the core storekeeper sees the reminders for the acts they work with |
//! | `ACCESS` of a method | `usecases/*.rs` | each method names its own object or right: `report_of`, `special`, `Public` |
//!
//! The template does not need a placement that shows an object without granting its permission,
//! `Placement::new(..).without_grant()` (for a card with personal data placed in a section whose
//! bricks must not open it): its objects hold no personal data.
//!
//! `build` guarantees that every code of the module is in its namespace (D03) and unique (D02);
//! that a part names only registered things (D05), and only the module's own objects or core
//! targets (a constant of `engine::access::{bricks, roles}`, a core section) (D06); and that some
//! brick grants each closed object (D13). A role names another module's document only through its
//! capability (`Part::by_cap`), never by its code.

use engine::access::{
    Brick, DocAction, Grant, Level, Part, Perm, RoleSeed, Special, bricks, roles,
};
use engine::sections::Section;

use crate::documents::template_operation::TemplateOperation;
use crate::model::SECTION;
use crate::model::catalogs::TemplateItem;
use crate::reports::TEMPLATE_STATEMENT;

/// A special permission of the module (`special:template.term_reminders`): the list of acts whose
/// storage term is ending (`template.termReminder.list`). It implies `READ` on the acts, so whoever
/// receives the reminders can open the act behind each one.
pub const TERM_REMINDERS: Special = Special::new(
    "template.term_reminders",
    "Нагадування про строки зберігання",
)
.implies(&[Perm::document::<TemplateOperation>(DocAction::Read)]);

/// The module's brick, covering a custodian's work: the storage places and the acts (every action),
/// the statement (closed: only a brick that names it grants it) and the reminders.
pub const CUSTODY: Brick = Brick::new(
    "template.custody",
    "Відповідальне зберігання: робота",
    &[
        Part::cat::<TemplateItem>(Level::Work),
        Part::doc::<TemplateOperation>(Level::Work),
        Part::Perm(Perm::report(TEMPLATE_STATEMENT)),
        Part::Perm(Perm::special(&TERM_REMINDERS)),
    ],
);

/// The module's seeded role: the module's brick and the view of «Склад» (the items, units and
/// counterparties it chooses come with the documents it reads). Every database of an application
/// with the module gets it as a system role. A module with demo data can also seed a demo user in
/// this role (`engine::demo::DemoPerson::own`).
pub const CUSTODIAN: RoleSeed = RoleSeed::new(
    "template.custodian",
    "Зберігач цінностей",
    &[
        Part::Brick(&CUSTODY),
        Part::Section(Section::Inventory, Level::View),
    ],
)
.description(
    "Місця зберігання, акти й відомість відповідального зберігання, нагадування про строки",
)
.start_section(SECTION);

/// The closed statement in the brick of the core «Звіти ГК» (`gl_reports`): the chief accountant,
/// the manager and the tax accountant run it with the trial balance and the account card.
pub const STATEMENT_TO_GL_REPORTS: Grant = Grant::into_brick(
    bricks::GL_REPORTS,
    &[Part::Perm(Perm::report(TEMPLATE_STATEMENT))],
);

/// The acts and the places in the core's «Склад: перегляд»: they are in the section of the module,
/// so a brick of another section gets them only through this contribution.
pub const CUSTODY_TO_INVENTORY_VIEW: Grant = Grant::into_section(
    Section::Inventory,
    Level::View,
    &[
        Part::cat::<TemplateItem>(Level::View),
        Part::doc::<TemplateOperation>(Level::View),
    ],
);

/// The same in «Склад: робота»: every action.
pub const CUSTODY_TO_INVENTORY_WORK: Grant = Grant::into_section(
    Section::Inventory,
    Level::Work,
    &[
        Part::cat::<TemplateItem>(Level::Work),
        Part::doc::<TemplateOperation>(Level::Work),
    ],
);

/// The reminders in the role of the core «Бухгалтер складу»: he works with the acts.
pub const REMINDERS_TO_INVENTORY_ACCOUNTANT: Grant = Grant::into_role(
    roles::INVENTORY_ACCOUNTANT,
    &[Part::Perm(Perm::special(&TERM_REMINDERS))],
);

/// Contributes the permissions of the module to the points of the core (`engine::access`).
pub(crate) fn register(m: &mut engine::ModuleBuilder<'_>) {
    m.contribute::<engine::access::Specials>(TERM_REMINDERS);
    m.contribute::<engine::access::Bricks>(CUSTODY);
    m.contribute::<engine::access::RoleSeeds>(CUSTODIAN);
    m.contribute::<engine::access::Grants>(STATEMENT_TO_GL_REPORTS);
    m.contribute::<engine::access::Grants>(CUSTODY_TO_INVENTORY_VIEW);
    m.contribute::<engine::access::Grants>(CUSTODY_TO_INVENTORY_WORK);
    m.contribute::<engine::access::Grants>(REMINDERS_TO_INVENTORY_ACCOUNTANT);
}
