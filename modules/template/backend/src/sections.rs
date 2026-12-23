//! The module in the client's menu: its own section with its catalog, document and report. The
//! section and every placement go through one channel, `m.menu`, and only objects of the module
//! itself are placed: a core type is placed by the extension that adds to it (`d.place`), and
//! another module's type by that module.

use engine::app::{ItemRef, Menu};
use engine::meta::Placement;
use engine::sections::{Action, SectionRef};
use engine::{AccountingArea, ModuleBuilder, SectionMeta};

use crate::documents::template_operation::TemplateOperation;
use crate::model::SECTION;
use crate::model::catalogs::TemplateItem;
use crate::reports::TEMPLATE_STATEMENT;

/// The section of the module, labelled with the module name. `order` 45 puts it after the core's
/// «Склад» (40). Its «Можливості програми» page is that of «Склад» until the module brings its own
/// page (an `id` of `engine/docs/help/index.yaml`).
fn section() -> SectionMeta {
    SectionMeta::new(
        SECTION,
        "Відповідальне зберігання (шаблон модуля)",
        "inventory_2",
        45,
        "inventory",
        AccountingArea::Stock,
        "Цінності поклажодавців на зберіганні: акти приймання й повернення, місця зберігання, залишки",
    )
}

/// Declares the section and places the module's objects in it (the number is the order inside the
/// group). A placement gives the object's permissions to the bricks of the section, which the build
/// makes from the section's placements (`template_view`, `template_work`): they get the catalog and
/// the document, while the closed statement is only shown there (`crate::model::access`).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.menu(Menu::section(section()));
    for (item, place) in [
        (
            ItemRef::of::<TemplateItem>(),
            Placement::new(SECTION, "catalogs", 10),
        ),
        (
            ItemRef::of::<TemplateOperation>(),
            Placement::new(SECTION, "documents", 10),
        ),
        (
            ItemRef::report(TEMPLATE_STATEMENT),
            Placement::new(SECTION, "reports", 10),
        ),
    ] {
        m.menu(Menu::place(item, place));
    }
    // The screen of the module's program settings (`model/settings.rs`), filtered to this module.
    // There is one such screen per section (D02), so it goes in the module's own section, never in
    // a shared one.
    m.menu(Menu::processor(engine::settings::screen(
        m.id(),
        SECTION,
        900,
    )));
    // The «Створити» action on the section's workplace: a new document of the module's own type,
    // its place among the section's actions (the first five are the keys 1…5 of the page) and the
    // line under its name, the primary document it prints. It grants no right: anyone who may
    // create the operation sees it.
    m.menu(Menu::action(
        Action::create::<TemplateOperation>(SectionRef::own(SECTION), 10)
            .hint("акт приймання-передачі цінностей"),
    ));
}
