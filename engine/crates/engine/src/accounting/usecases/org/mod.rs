//! `org.*`: an organization's details and the «Нове підприємство» wizard.

mod create;
mod requisites_validate;

pub use create::{OrgCreate, OrgSetupInput};
pub use requisites_validate::{OrgCheckRequisitesInput, OrgRequisitesValidate};

use crate::app::CoreBuilder;

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(OrgRequisitesValidate).usecase(OrgCreate);
}
