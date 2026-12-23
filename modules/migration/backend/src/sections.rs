//! The module's entry in the client's sections: the processor of the migration from BAS / 1С in
//! «Головне». The number is the order inside the group (`meta.sections` sorts by it), next to the
//! core's «Нове підприємство» wizard. The processor is restricted: the «Налаштування обліку» brick
//! grants it, not «Головне» (`crate::access`).

use engine::ModuleBuilder;
use engine::accounting::sections::standard_processor;
use engine::app::Menu;

use crate::access::{MIGRATION_TO_SETUP, PROCESSOR};

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.menu(Menu::processor(
        standard_processor(PROCESSOR, "Перенесення з BAS / 1С", "main", 35)
            .route("/migration")
            .method("migration.preview")
            .hint("Довідники й залишки з файлів XLSX / CSV, збережених у BAS")
            .restricted(),
    ));
    m.contribute::<engine::access::Grants>(MIGRATION_TO_SETUP);
}

#[cfg(test)]
mod tests {
    use crate::MigrationModule;
    use engine::testing::TestApp;

    #[test]
    fn the_processor_is_in_main_after_the_wizard() {
        let t = TestApp::builder().module(MigrationModule).build();
        let main: Vec<(&str, u32)> = t
            .app
            .processors()
            .filter(|p| p.section == "main")
            .map(|p| (p.code.as_str(), p.order))
            .collect();
        assert!(main.contains(&("main.setup", 30)), "{main:?}");
        assert!(main.contains(&("main.migration", 35)), "{main:?}");
    }
}
