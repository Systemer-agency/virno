//! The module's section in the core catalog `tax` (the extension `Of<Tax>`).

use engine::core_catalogs::{TaxAccountRule, TaxData, TaxRoot};
use engine::extension::{Checks, Draft, Extension, Of, Phase, Read, TargetField};
use engine::kinds::Tax;
use engine::prelude::*;
use engine::typed::{CatalogFields, NoTables};

/// The module's field in the core catalog `tax`. A local tax is paid to the budget of the community
/// where the object is (п. 266.9.1, 287.3, пп. 267.8.2 ПКУ), so its payment names the community.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct LocalOfTax {
    #[field(
        label = "Місцевий податок (сплата до бюджету громади)",
        hint = "Платіжна інструкція зі сплати такого податку має поле «Громада»; розрахунки з бюджетом — за громадами"
    )]
    pub local: bool,
}

/// A tax of the module paid to the budget of a community (`local` of the `tax` catalog).
pub fn is_local(tax: &CatalogItem) -> Result<bool> {
    Ok(tax
        .data_draft::<LocalOfTax>()
        .strict()?
        .local
        // saturate: a blank flag of a card is off
        .unwrap_or(false))
}

/// Adds the field at the end of the tax card and guards the account of the module's taxes. The
/// module accrues, reports and pays them on 641 «Розрахунки за податками» (Інструкція № 291,
/// рах. 64: «інші податки»; `model::accounts::TAXES`), so their card keeps 641: the card's account
/// and the module's account never diverge (everywhere else the account of a tax is read from its
/// card).
impl Extension for LocalOfTax {
    type On = Of<Tax>;
    type Fields = Self;
    type Tables = NoTables;
    const GUARDS: &'static [TargetField<Of<Tax>>] = &[TargetField::owner(TaxData::F.account)];

    fn check(
        r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        if phase != Phase::Commit
            || !crate::model::taxes::LocalTax::ALL
                .iter()
                .any(|t| t.code() == on.item.code)
        {
            return Ok(());
        }
        let Some(account) = on.data.account.as_ref() else {
            return Ok(());
        };
        // The local taxes are taxes (ПКУ ст. 10; the module has no levies): 641 itself.
        if let Some(problem) = TaxAccountRule::Exactly(TaxRoot::Taxes).problem(
            &r.chart()?,
            &on.item.name,
            account.code(),
        ) {
            out.error_on(TargetField::owner(TaxData::F.account), problem);
        }
        Ok(())
    }
}
