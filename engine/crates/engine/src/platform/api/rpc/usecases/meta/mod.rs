//! `meta.*` — metadata for the client's generated forms, `choice.links.calculate` (field links of
//! catalog item forms and report params) and the catalogue of the book rules (`meta.invariants`);
//! the notice catalogue is `notices.list`. The registry of calculation rules is served by the
//! explanations module of another edition.

mod accounts;
mod catalog_types;
mod closing_steps;
mod document_types;
mod info_registers;
mod invariants;
mod links_calculate;
mod model;
mod policy_options;
mod registers;
mod reports;
mod sections;
mod subconto_kinds;

pub use accounts::{MetaAccounts, MetaAccountsInput};
pub use catalog_types::MetaCatalogTypes;
pub use closing_steps::MetaClosingSteps;
pub use document_types::MetaDocumentTypes;
pub use info_registers::MetaInfoRegisters;
pub use invariants::{MetaInvariants, MetaInvariantsInput};
pub use links_calculate::{ChoiceLinksCalculate, ChoiceLinksInput};
pub use model::{MetaModel, model_json};
pub use policy_options::MetaPolicyOptions;
pub use registers::MetaRegisters;
pub use reports::MetaReports;
pub use sections::{MetaSections, MetaSectionsInput};
pub use subconto_kinds::MetaSubcontoKinds;

use crate::app::CoreBuilder;

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.artifact(MetaCatalogTypes)
        .artifact(MetaDocumentTypes)
        .artifact(MetaReports)
        .artifact(MetaAccounts)
        .artifact(MetaClosingSteps)
        .artifact(MetaRegisters)
        .artifact(MetaInfoRegisters)
        .artifact(MetaSubcontoKinds)
        .artifact(MetaSections)
        .artifact(MetaPolicyOptions)
        .usecase(ChoiceLinksCalculate)
        .artifact(MetaModel)
        .artifact(MetaInvariants);
}
