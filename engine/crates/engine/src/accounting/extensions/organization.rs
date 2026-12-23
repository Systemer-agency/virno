//! The extensions of the core on the card of an organization (`Of<Organization>`; the card is in
//! `accounting/catalogs/organization.rs`, which knows about neither):
//!
//! | extension | area | what | registered by |
//! |---|---|---|---|
//! | [`TaxStatusOnCard`] | `tax_profile` | today's tax status from the dated history in the card fields `taxSystem`, `vatPayer` (read-only); stored values are kept on save | `tax_profile::register` |
//! | [`TypicalPolicyOfNew`] | `policy` | the typical accounting policy of a new organization | `policy::register` |
//!
//! An extension of the core on a card of the core is not D06: the core is one module with many
//! areas (`platform/declare/d06_foreign.rs`).

use crate::accounting::catalogs::OrganizationData;
use crate::accounting::kinds::Organization;
use crate::accounting::policy;
use crate::accounting::tax_profile::card::{self, STATUS_FIELDS, STATUS_HINT};
use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::extension::{
    Draft, Event, ExtRow, Extension, Of, Read, States, TargetField, Values, same_str,
};
use crate::field_states::FieldState;
use crate::posting::PostingReads;
use crate::typed::{FieldSet, NoFields, NoTables};

/// The card fields the dated history computes ([`STATUS_FIELDS`] of `tax_profile::card`), as
/// fields of the card: the owner of `GUARDS` and `FILLS`.
const STATUS: [TargetField<Of<Organization>>; 2] = [
    TargetField::owner(<OrganizationData as FieldSet>::F.tax_system),
    TargetField::owner(<OrganizationData as FieldSet>::F.vat_payer),
];

// The history and the card name the same fields.
const _: () = assert!(
    same_str(STATUS[0].name(), STATUS_FIELDS[0]) && same_str(STATUS[1].name(), STATUS_FIELDS[1])
);

/// Today's tax status on an organization's card (`tax_profile::card`): if the dated history has a
/// record for today, the card shows its status read-only, and saving keeps the stored fields (the
/// fallback for dates the history does not cover).
pub struct TaxStatusOnCard;

impl Extension for TaxStatusOnCard {
    type On = Of<Organization>;
    type Fields = NoFields;
    type Tables = NoTables;
    /// A value other than the one the card shows and the stored one is a field error.
    const GUARDS: &'static [TargetField<Of<Organization>>] = &STATUS;
    /// The fields the history computes (`Values::owner_value`) and a save puts back
    /// (`ExtRow::keep_stored`).
    const FILLS: &'static [TargetField<Of<Organization>>] = &STATUS;

    /// Saving the card of an organization with status documents: status fields the accountant
    /// changed are errors, and the stored fields stay.
    fn fill(r: &dyn PostingReads, on: &Read<Self>, ext: &mut ExtRow<'_, Self>) -> Result<()> {
        let Some(stored) = r.catalog_item_opt(&on.item.id)? else {
            return Ok(());
        };
        let Some(shown) = card::status_shown(r, &on.item.id, &stored)? else {
            return Ok(());
        };
        Error::check(card::changed_fields(r, &stored, &shown, &on.item)?)?;
        let f = <OrganizationData as FieldSet>::F;
        ext.keep_stored(r, f.tax_system)?;
        ext.keep_stored(r, f.vat_payer)
    }

    /// The card fields of an organization with status documents are read-only, with the reason
    /// shown; with none, the card sets them.
    fn states(
        r: &dyn crate::posting::BoundedReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        out: &mut States<Self>,
    ) -> Result<()> {
        // An organization with status documents has no setter of the fields, a stored one only: a
        // new card sets them.
        let with_status = r.catalog_item_opt(&on.item.id)?.is_some()
            && !crate::accounting::tax_profile::status_doc::timeline(r, &on.item.id)?.is_empty();
        if with_status {
            for f in STATUS {
                out.state(f.name(), FieldState::read_only().with_hint(STATUS_HINT));
            }
        }
        Ok(())
    }

    /// Every card in the API (list rows included) shows today's status of the history. Returns the
    /// values of the card fields; with none, the card's own values apply.
    fn values(
        r: &dyn PostingReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        out: &mut Values<Self>,
    ) -> Result<()> {
        let Some(status) = card::status_today(r, &on.item.id)? else {
            return Ok(());
        };
        // `DatedTaxStatus::put_into` defines the shape of the fields; it is the only place where
        // the history replaces the card fields.
        let mut data = serde_json::Map::new();
        status.put_into(&mut data);
        // The keys of the history are those of the card fields (the `const` check above).
        for (f, key) in STATUS.into_iter().zip(STATUS_FIELDS) {
            if let Some(v) = data.remove(key) {
                out.owner_value(f, v);
            }
        }
        Ok(())
    }
}

/// The typical accounting policy of a new organization from the first day of its accounting
/// (`policy`): recorded in the transaction that creates the card, whoever creates it.
pub struct TypicalPolicyOfNew;

impl Extension for TypicalPolicyOfNew {
    type On = Of<Organization>;
    type Fields = NoFields;
    type Tables = NoTables;

    fn after(tx: &mut WriteCtx<'_>, on: &Read<Self>, _ext: &Draft<Self>, e: Event) -> Result<()> {
        match e {
            Event::Created => policy::record_for_new(tx, &on.item),
            // A card has no other event.
            Event::Posted | Event::Unposted | Event::Deleted => Ok(()),
        }
    }
}
