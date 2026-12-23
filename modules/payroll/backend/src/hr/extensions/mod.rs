//! What the «Кадри» area adds to the objects it does not own, one file per target.
//!
//! * [`employee`]: the employment, the pay and the vacation rights on the core card `employee` (two
//!   parts: after «РНОКПП» and at the end of the card), its checks, its place in «Кадри» and
//!   «Зарплата», and the documents and contracts of its history;
//! * [`position`]: the profession of the classifier before the code on the core card `position`,
//!   the norms of the staffing table, the code from the profession and its checks;
//! * [`person`]: the HR data of the natural person (`person`): the fields, the tables and their
//!   checks;
//! * [`division`]: the soft condition «працює зараз» on the responsible person of a division;
//! * [`money_documents`]: the soft condition «працює на дату документа» on the employee of the
//!   money documents and of the advance report of other modules.

pub mod division;
pub mod employee;
pub mod money_documents;
pub mod person;
pub mod position;

use engine::ModuleBuilder;
use engine::caps::refs::{
    AdvanceReport, MoneyPaymentBank, MoneyPaymentCash, MoneyReceiptBank, MoneyReceiptCash,
};

use money_documents::EmployedOnDocDate;

/// Registers the extensions of the core cards: the employee and the position (the parts of each in
/// the order of the card) and the person.
pub fn register_cards(m: &mut ModuleBuilder<'_>) {
    m.extend::<crate::hr::model::catalogs::employee::EmployeeJob>()
        .extend::<crate::hr::model::catalogs::employee::EmployeeTerms>()
        .extend::<crate::hr::model::catalogs::position::PositionProfession>()
        .extend::<crate::hr::model::catalogs::position::PositionHr>()
        .extend::<crate::hr::model::catalogs::person::PersonHr>();
    // The tab number of a new card.
    m.code_generator(
        <engine::kinds::Employee as engine::typed::Kind>::CODE,
        std::sync::Arc::new(crate::hr::model::catalogs::employee::tab_number),
    );
    // The derived «Рахунок витрат» of the card: the account of the division.
    m.derive_rule(
        crate::hr::model::catalogs::employee::WAGE_ADDRESS_RULE,
        engine::meta::derived::or_gone(crate::hr::model::catalogs::employee::derive_wage_address),
    );
    // The core position's «Код за Класифікатором професій» is derived from the code of its
    // profession.
    {
        use crate::hr::model::catalogs::position::{
            KP_CODE_RULE, PositionProfession, derive_kp_code,
        };
        m.derive_rule(
            KP_CODE_RULE,
            engine::meta::derived::or_undecided(derive_kp_code),
        )
        .derive_field(
            <engine::people::position::Position as engine::typed::Kind>::CODE,
            engine::people::position::PositionData::F
                .classifier_code
                .name(),
            KP_CODE_RULE,
            &[PositionProfession::F.profession.name()],
        );
    }
}

/// Registers the conditions for the employee fields on the forms of the core and of other modules
/// (after the employment predicates, `crate::hr::model::choice`): first the division, then the
/// documents by their capabilities.
pub fn register_choices(m: &mut ModuleBuilder<'_>) {
    m.extend::<division::ResponsibleEmployed>()
        .extend::<EmployedOnDocDate<MoneyReceiptBank>>()
        .extend::<EmployedOnDocDate<MoneyPaymentBank>>()
        .extend::<EmployedOnDocDate<MoneyReceiptCash>>()
        .extend::<EmployedOnDocDate<MoneyPaymentCash>>()
        .extend::<EmployedOnDocDate<AdvanceReport>>();
}
