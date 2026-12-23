//! The step `retail.defaults` of the wizard «Нове підприємство» (`org.create`).

use engine::core_catalogs::OrganizationData;
use engine::prelude::*;

use crate::model::nonpayer::ensure_contract;

/// The step of the wizard «Нове підприємство» that creates the contract «Роздрібна торгівля» for
/// a new organization with retail (`hasRetail`).
pub struct RetailSetup;

impl SetupStep for RetailSetup {
    fn code(&self) -> &str {
        "retail.defaults"
    }

    fn order(&self) -> u32 {
        // After the organization (10); before the opening balances (60, 70).
        15
    }

    fn run(
        &self,
        ctx: &mut WriteCtx<'_>,
        _draft: &SetupDraft,
        state: &mut SetupState,
    ) -> Result<()> {
        let org = state.org()?;
        let profile = ctx.catalog_item(&org)?;
        if profile
            .data_draft::<OrganizationData>()
            .strict()?
            .has_retail
            // saturate: a blank flag of the policy means no retail
            .unwrap_or(false)
        {
            ensure_contract(ctx, &org)?;
        }
        Ok(())
    }
}
