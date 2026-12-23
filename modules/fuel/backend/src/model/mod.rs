//! The model of the module: its code, its predefined expense items (`Predefined` of the core:
//! resolved by the stable code, never by a name) and the roles of its parties, the accounts, the
//! accounting policy section `fuel` ([`policy`]), the dated limits of the norms of transport work
//! ([`params`]), the field metadata shared by the vehicle card and the waybill ([`fields`]), the
//! tank of a vehicle ([`tank`]), the norms in force (a typed read of the information register
//! `fuel.norms`, [`norms_in_force`]) and the catalogs ([`catalogs`]).

pub mod accounts;
pub mod catalogs;
pub mod fields;
pub mod norms;
pub mod norms_in_force;
pub mod policy;
pub mod tank;

use engine::ModuleBuilder;
use engine::core_catalogs::Predefined;
use engine::kinds::ExpenseItem;

/// Module code.
pub const MODULE: &str = "fuel";

/// Expense item of fuel within the norm (92, administrative): «Паливно-мастильні матеріали».
pub const FUEL_EXPENSE: Predefined<ExpenseItem> = Predefined::new("fuel");
/// Expense item of fuel above the norm (949): «Перевитрата палива понад норми».
pub const OVER_NORM_EXPENSE: Predefined<ExpenseItem> = Predefined::new("fuel_over_norm");

/// The party roles in the documents of the module (each has its entry in the program's glossary).
/// The culpable person is the shared role of the core (`PartyRole::CULPABLE_PERSON`).
pub mod roles {
    use engine::meta::PartyRole;

    /// Водій: the driver of a trip — the person the waybill is issued to and who signs it
    /// (the waybill, the rows of the write-off act).
    pub const DRIVER: PartyRole = PartyRole::new(
        "DRIVER",
        "Водій",
        "Закон № 996-XIV, ст. 9 ч. 2 (особа, відповідальна за господарську операцію, у первинному документі) (норму ще звіряємо)",
    );
}

/// Registers the policy section and the catalogs of the module.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    policy::register(m);
    catalogs::register(m);
}
