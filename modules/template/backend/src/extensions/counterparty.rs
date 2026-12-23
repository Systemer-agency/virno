//! The safekeeping contract on a counterparty card (`Of<Counterparty>`, a core catalog). The
//! custodian keeps an owner's values under a safekeeping contract (ЦКУ ст. 936; ст. 937 ч. 1
//! requires writing in the cases of ст. 208), so the owner's card names it. The core does not know
//! these fields: without the module the card has none. A field on a core card carries its module's
//! code in its name (`templateContract`), so two modules that extend the same card never declare
//! the same field (D02).
//!
//! This one extension shows every part of the trait (`engine::extension`):
//!
//! | part | here | why |
//! |---|---|---|
//! | `Fields` | [`TemplateContract`] | its own fields, read back with `item.data_draft::<TemplateContract>()` |
//! | `ANCHOR` | after «Адреса» | where the fields appear on the owner's card |
//! | `fill` | trims the number | runs before the save checks, so the card stores the number it prints |
//! | `check(Phase)` | `Commit`: a number and a date together | errors go only on its own fields: `out.error` takes only `TemplateContract::F.<field>` (`FieldId<T, TemplateContract>`), so a field of the card does not compile |
//! | `states` | the date is required once there is a number | the state of a field on this card, for the form only (`catalog.get`): it costs nothing on the rows of `catalog.list` |
//!
//! It does not implement what it does not need: `values` (a value the API shows instead of the
//! stored one, on every row of a list), `GUARDS` / `FILLS` (the card fields it may block or fill:
//! `TargetField::owner(CounterpartyData::F.<field>)`), `MOVES` (its registers on a document:
//! `RegisterKey::of::<Record>()`), `contribute`, `after`.

use engine::core_catalogs::CounterpartyData;
use engine::extension::{Anchor, Checks, Draft, ExtRow, Extension, Of, Phase, Read, States};
use engine::field_states::FieldState;
use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::typed::{CatalogFields, NoTables};

/// The fields the module adds to the card of a counterparty.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct TemplateContract {
    #[field(
        label = "Договір зберігання №",
        hint = "Для поклажодавця: номер договору, за яким організація зберігає його цінності"
    )]
    pub template_contract: Option<String>,
    #[field(label = "Договір зберігання від")]
    pub template_contract_date: Option<Date>,
}

impl Extension for TemplateContract {
    type On = Of<Counterparty>;
    type Fields = Self;
    type Tables = NoTables;
    // The fields go next to the address, because safekeeping acts name these details together;
    // without an anchor (`End`) they go to the end of the card.
    const ANCHOR: Anchor = Anchor::After(CounterpartyData::F.address.name());

    /// Stores the number as it is printed: without surrounding spaces, and a blank number counts as
    /// none. `ext` writes only the extension's fields (`Self::F`); writing a field of the card does
    /// not compile.
    fn fill(_r: &dyn PostingReads, _on: &Read<Self>, ext: &mut ExtRow<'_, Self>) -> Result<()> {
        let f = Self::F;
        if let Some(number) = ext.read(f.template_contract)? {
            let trimmed = number.trim();
            if trimmed.is_empty() {
                ext.unset(f.template_contract);
            } else if trimmed != number {
                ext.write(f.template_contract, trimmed.to_string());
            }
        }
        Ok(())
    }

    /// A contract is a number plus a date: one without the other does not identify a contract. This
    /// is checked only on saving (`Commit` blocks with 1001); showing the card (`Edit`) and marking
    /// it for deletion (`Withdraw`) have nothing to check. A `match` lists every phase, so a new
    /// phase does not compile until the extension decides about it.
    fn check(
        _r: &dyn engine::BoundedReads,
        _on: &Read<Self>,
        ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        match phase {
            Phase::Commit => {
                let f = Self::F;
                match (&ext.template_contract, ext.template_contract_date) {
                    (Some(_), None) => {
                        out.error(f.template_contract_date, "Вкажіть дату договору зберігання");
                    }
                    (None, Some(_)) => {
                        out.error(f.template_contract, "Вкажіть номер договору зберігання");
                    }
                    (Some(_), Some(_)) | (None, None) => {}
                }
            }
            Phase::Edit | Phase::Withdraw => {}
        }
        Ok(())
    }

    /// Makes the date required on the form once a number is entered (on saving, the error from
    /// `check` says the same). Only the card form (`catalog.get`) asks for field states, never a
    /// row of `catalog.list`.
    fn states(
        _r: &dyn engine::BoundedReads,
        _on: &Read<Self>,
        ext: &Draft<Self>,
        out: &mut States<Self>,
    ) -> Result<()> {
        if ext.template_contract.is_some() {
            out.state(
                Self::F.template_contract_date.name(),
                FieldState::required(),
            );
        }
        Ok(())
    }
}
