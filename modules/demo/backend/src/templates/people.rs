//! The demo people of every template (`engine::demo::people`): one fictional person, with the
//! password `demo`, in each role seeded by the core that works with the books, so a user can log in
//! as the treasurer, the payroll accountant, the HR officer… and see the program as that accountant
//! does. The open program seeds no role of the areas, so of these people only the chief accountant
//! is there, in the role «Бухгалтер» (`DemoPerson::or_open`). No demo person manages the users and
//! the database («Адміністратор», «Адміністратор системи»): the creator of the database is its
//! administrator, and a known password must not give out rights to the database
//! (`engine::demo::people` rejects such a role). The people are the same in every template, because
//! the roles are those of every database, regardless of what its company does. A module with its
//! own role adds its person with its own part (`DemoPerson::own`). The list is the table
//! «Демо-люди» in the help file `engine/docs/help/19-admin.md`.

use engine::access::roles;
use engine::demo::{Demo, DemoPart, DemoPerson};
use engine::{ModuleBuilder, Result};

use super::TEMPLATES;

/// The demo people for the roles of the core, in the order of the table of roles.
pub const PEOPLE: &[DemoPerson] = &[
    // The open program seeds no role of the areas, so there the chief accountant is «Бухгалтер» (as
    // on the demo stand).
    DemoPerson::new(
        "Ганна Литвиненко",
        "Головний бухгалтер",
        roles::CHIEF_ACCOUNTANT,
    )
    .or_open(roles::ACCOUNTANT),
    DemoPerson::new("Петро Мирошниченко", "Керівник", roles::MANAGER),
    DemoPerson::new(
        "Ірина Гончаренко",
        "Бухгалтер з продажу",
        roles::SALES_ACCOUNTANT,
    ),
    DemoPerson::new(
        "Андрій Кравчук",
        "Бухгалтер із закупівель",
        roles::PURCHASES_ACCOUNTANT,
    ),
    DemoPerson::new("Оксана Демченко", "Казначей", roles::TREASURER),
    DemoPerson::new(
        "Людмила Ткачук",
        "Бухгалтер із зарплати",
        roles::PAYROLL_ACCOUNTANT,
    ),
    DemoPerson::new("Наталія Остапчук", "Кадровик", roles::HR_OFFICER),
    DemoPerson::new("Світлана Руденко", "Бухгалтер з ПДВ", roles::VAT_ACCOUNTANT),
    DemoPerson::new(
        "Юлія Тарасенко",
        "Податковий бухгалтер",
        roles::TAX_ACCOUNTANT,
    ),
    DemoPerson::new(
        "Михайло Олійник",
        "Бухгалтер з ОЗ",
        roles::ASSETS_ACCOUNTANT,
    ),
    DemoPerson::new(
        "Тетяна Захарченко",
        "Бухгалтер складу",
        roles::INVENTORY_ACCOUNTANT,
    ),
];

/// The position of the part in the setup of every template: after the master data and the opening
/// balances of the modules. The people change no record of the books.
const ORDER: u32 = 990;

fn people(demo: &mut Demo<'_, '_>) -> Result<()> {
    demo.people(PEOPLE)
}

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    for t in TEMPLATES {
        m.demo(DemoPart::setup(
            t.code,
            ORDER,
            "Демо-люди в ролях (пароль demo)",
            people,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::PEOPLE;

    #[test]
    fn one_person_a_role_and_unique_names() {
        let mut roles: Vec<&str> = PEOPLE.iter().map(|p| p.role).collect();
        roles.sort_unstable();
        roles.dedup();
        assert_eq!(roles.len(), PEOPLE.len());
        let mut names: Vec<String> = PEOPLE
            .iter()
            .map(|p| engine::users::name_key(p.name))
            .collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), PEOPLE.len());
        assert!(!roles.contains(&engine::access::roles::ADMINISTRATOR.code()));
    }
}
