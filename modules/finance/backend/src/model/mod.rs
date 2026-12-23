//! The model of the module: its code and menu section, the kinds of financial contracts
//! ([`fin_kind`]), the financial terms of a contract ([`terms`]), a financial contract read from
//! the core catalog `contract` ([`contract`]), the moment its state is read at ([`at`]), the
//! accounts ([`accounts`]) and the items ([`items`]) it posts to and the section «Фінансові
//! інструменти» of the accounting policy ([`policy`]). The section «Фінансові умови» of the
//! contract card is an extension of the core catalog (`crate::extensions::contract`).

pub mod accounts;
pub mod at;
pub mod contract;
pub mod fin_kind;
pub mod items;
pub mod norms;
pub mod policy;
pub mod settings;
pub mod terms;

use engine::ModuleBuilder;

/// Code of the module (`ModuleInfo.code`, `DocumentTypeMeta.module`, the RPC prefix).
pub const MODULE: &str = "finance";
/// The UI section where the module places its types: its documents and reports are in «Банк і каса»
/// (section `cash`), because a separate section would shift the Alt+digit hotkeys of «ОЗ і НМА» and
/// «ПДВ».
pub const SECTION: &str = "cash";

/// Registers the policy section (the `contract` core catalog extension is in
/// [`crate::extensions`]).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    policy::register(m);
    settings::register(m);
}

/// Records the module's document types that have no print form of their own (`Manifest::unprinted`,
/// D13 of `App::build`). These are gaps in the product, and the list may only shrink
/// (`server/tests/it/d13_exceptions.txt`).
pub(crate) const UNPRINTED: &str = "the document type has no print form of its own yet";
