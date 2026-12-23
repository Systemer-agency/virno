//! «Люди» (service `people`): the shared cards of the persons of an organization, referenced by
//! every module and by the chart of accounts. Each is defined once, in the core, and extended by
//! the module that keeps the personnel records.
//!
//! | file | what |
//! |---|---|
//! | [`person`] | the natural person `person` (tenant-level card: full name, РНОКПП, passport, children, tax benefits) |
//! | [`employee`] | the base card `employee` for an employee record of an organization: the person, РНОКПП, tab number (the code), division, position, hire and dismissal dates |
//! | [`position`] | the base card `position` (посада): its name and its code in the Класифікатор професій ДК 003:2010 |
//! | [`mvo`] | the field «Матеріально відповідальна особа» on documents and cards (a reference to an employee record working on the date) and the signatory of the forms: the name from the person card, the position on the date |
//! | [`signer`] | the other persons on a document or a card: the master, the storekeeper, the head of a shop and the approver are references to an employee record working on the date; the cashier and the person who checked the military registration are references to a natural person working in the organization or the entrepreneur himself; also the name of a person card |
//!
//! The cards are always registered, so an application without mod-payroll (a module's `TestApp`)
//! has them too, and the subconto «Працівники» of 372, 66, 663 and the register `accountable` point
//! to a real catalog. mod-payroll adds what only the payroll and the personnel records need,
//! through `AppBuilder::catalog_extension_after` (fields in their place on the card),
//! `catalog_before_save`, `catalog_validate`, `catalog_warnings` and `catalog_related`: for
//! `employee`, the employment type, the salary, the tax benefits, the ESV category, the schedules
//! and the vacation entitlements; for `position`, the profession, the staff salary and the duties.
//!
//! Law: Закон № 996-XIV ст. 9 (посади осіб, відповідальних за господарську операцію, у первинних
//! документах); ПКУ п. 70.2 (РНОКПП — 10 цифр); КЗпП ст. 24, 36 (прийняття і звільнення);
//! Класифікатор професій ДК 003:2010 (наказ Держспоживстандарту від 28.07.2010 № 327).

pub mod commission;
pub mod employee;
pub mod mvo;
pub mod person;
pub mod position;
pub mod signer;

use kernel::Id;

use crate::catalog::CatalogItem;
use crate::error::Result;
use crate::fields::Fields;
use crate::posting::PostingReads;

pub use commission::{
    COMMISSION_LABEL, COMMISSION_TABLE, CommissionDraft, CommissionMember, check_commission,
    in_order, working_commission,
};
pub use employee::{EMPLOYED_ON, EMPLOYEE, EmployeeCatalog, EmployeeData};
pub use mvo::{
    MVO_LABEL, MVO_ON, Signatory, mvo, mvo_of_card, signatory, signatory_of, warehouse_mvo,
    working_mvo, works_on,
};
pub use position::{POSITION, PositionCatalog};
pub use signer::{
    PERSON_OF_ORG_ON, employed_on, entrepreneur_person, person_name, person_of_record,
    person_signatory, person_signer, person_signer_of_card, signer, signer_of_card,
    working_person_signer, working_signer,
};

/// Code of the natural person catalog.
pub const PERSON: &str = "person";

/// The label of a person's full name, the standard `name` of person and employee cards, so the
/// orders, the personal card П-2, the payment sheet and the lists call it that.
pub const FULL_NAME_LABEL: &str = "Прізвище, ім'я, по батькові";

/// Field of the base card `employee`: the position (a reference to [`POSITION`]).
pub const POSITION_FIELD: &str = <EmployeeData as crate::typed::FieldSet>::F.position.name();

/// The position of an employee card (`None` without one): its name as the signatures of the
/// primary documents print it (ст. 9 Закону № 996-XIV).
pub fn position_of(ctx: &dyn PostingReads, employee: &CatalogItem) -> Result<Option<String>> {
    match employee.data.get_id(POSITION_FIELD)? {
        Some(p) => ctx.repr(&p.to_string()).map(Some),
        None => Ok(None),
    }
}

/// The non-deleted employee cards of an organization (all organizations with `None`).
pub fn employees(ctx: &dyn PostingReads, org: Option<&Id>) -> Result<Vec<CatalogItem>> {
    ctx.catalog_items(EMPLOYEE, org)
}

/// Registers the base cards `employee` and `position` (the natural person is registered with the
/// other core catalogs).
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    // Personal data: its listing in «Довідники» grants no permission, while its places in «Кадри»
    // and «Зарплата» do.
    app.catalog(EmployeeCatalog)
        .unlisted()
        .typed::<crate::kinds::Employee>()
        .invariants();
    app.catalog(PositionCatalog);
    // Registers the predicate for a person of an operation who may be the entrepreneur himself (the
    // cashier, the person who checked the military registration).
    app.contribute::<crate::platform::app::ChoicePredicates>(signer::PERSON_OF_ORG_ON);
}
