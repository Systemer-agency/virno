//! The module's model: its code and menu section, the account it posts to ([`accounts`]), its
//! catalog ([`catalogs`]), the option in its accounting policy section with that option's check
//! ([`policy`]), its legal norms, one of each form ([`norms`]), its program settings
//! ([`settings`]), the party roles of its documents ([`roles`]) and its permissions ([`access`]: a
//! special permission, a brick, a seed role, its grants).

pub mod access;
pub mod accounts;
pub mod catalogs;
pub mod norms;
pub mod policy;
pub mod roles;
pub mod settings;

use engine::ModuleBuilder;

/// The module code: the code of its manifest, the prefix of its RPC methods (`template.*`), rules
/// (`template.*`) and object codes (`template.*`), and its section of the accounting policy
/// (`policy.template.*`). The module's metadata does not name it: the verb that registers an object
/// makes the module its owner.
pub const MODULE: &str = "template";

/// The menu section where the module places its types: its own section under its code
/// (`sections.rs` declares it), so a second module never clashes with it, since «Налаштування
/// програми розділу» is one item per section (D02). The start section of the seed role
/// (`access.rs`) names it. A module of one of the core's areas instead places its types in the
/// core's section by its type (`engine::sections::Section::Inventory.documents(900)`).
pub const SECTION: &str = MODULE;

/// Registers the catalog, the policy option with its check, the norms and the settings.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    catalogs::register(m);
    policy::register(m);
    norms::register(m);
    settings::register(m);
}
