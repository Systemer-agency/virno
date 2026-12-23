//! The rule for the card of a tax of the module (the extension `Of<Tax>` of the core catalog): the
//! settlement account is the sub-account for the kind of the payment or a sub-account below it
//! ([`FopTax::root`]; Інструкція № 291, рах. 64, 65). The core checks its own taxes the same way
//! (`engine::core_catalogs::TaxAccountRule`).

use engine::core_catalogs::{TaxAccountRule, TaxData};
use engine::extension::{Checks, Draft, Extension, Of, Phase, Read, TargetField};
use engine::kinds::Tax;
use engine::prelude::*;
use engine::typed::{NoFields, NoTables};

use crate::model::taxes::FopTax;

/// Checks the account on the card of a tax of the ФОП; it has no fields of its own.
pub struct FopTaxCard;

impl Extension for FopTaxCard {
    type On = Of<Tax>;
    type Fields = NoFields;
    type Tables = NoTables;
    const GUARDS: &'static [TargetField<Of<Tax>>] = &[TargetField::owner(TaxData::F.account)];

    fn check(
        r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        let Some(tax) = FopTax::of_code(&on.item.code).filter(|_| phase == Phase::Commit) else {
            return Ok(());
        };
        let Some(account) = on.data.account.as_ref() else {
            return Ok(());
        };
        if let Some(problem) =
            TaxAccountRule::Under(tax.root()).problem(&r.chart()?, &on.item.name, account.code())
        {
            out.error_on(TargetField::owner(TaxData::F.account), problem);
        }
        Ok(())
    }
}
