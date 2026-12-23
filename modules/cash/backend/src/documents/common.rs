//! Helpers shared by the money documents of the module: the check that enough money is available
//! before posting, the fields of a bank statement line, balance previews and the subconto of a
//! payment's accounts.
//!
//! The shared concepts are services of the core: a money holder and the movement of `cash` are in
//! [`engine::cash`] (`Holder`, `HolderKind`, `CashMove`); an amount in two currencies is
//! [`engine::fx::Money`]; the side of settlements, the split of a payment into the debt and the
//! advance and the `settlements` movement are in [`engine::settlements`]; the movement of
//! `accountable` is in [`engine::accountable`].

use engine::cash::{BankAccountData, BankAccountKind, CashDeskData};
use engine::cash::{CashRecord, Holder, HolderKind};
use engine::prelude::*;
use engine::typed::TypedRow;
use engine::typed::{AnyDocRef, Kind, Ref};

/// A text in a sentence: «Аванс від покупця» → «аванс від покупця».
pub(crate) fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Adds the card's name to an error in a card field that a document reads strictly (a value outside
/// its list or a malformed one): «У картці контрагента «…» поле «Вид»: недопустиме значення «…»».
/// The accountant posting the document then sees which card to fix. `card` is the catalog name in
/// the genitive («контрагента», «договору»). Any other error is returned unchanged.
pub(crate) fn in_card(card: &str, name: &str, e: Error) -> Error {
    let Error::Validation { messages } = e else {
        return e;
    };
    Error::Validation {
        messages: messages
            .into_iter()
            .map(|mut m| {
                m.message = format!("У картці {card} «{name}» {}", lower_first(&m.message));
                m
            })
            .collect(),
    }
}

/// The item of the catalog `K` seeded with `code` (`engine::seeding::seeded`), typed.
pub fn seeded_ref<K: Kind>(ctx: &dyn engine::BoundedReads, code: &str) -> Result<Option<Ref<K>>> {
    Ok(seeded(ctx, K::CODE, code)?.map(Ref::new))
}

/// Checks before posting that an outflow does not overdraw the holder. The engine runs the same
/// check after posting (and names the account too); checking here adds the balance and the amount
/// being written off to the message.
pub fn check_available(ctx: &PostingCtx<'_>, holder: &Holder, outflow: Amount) -> Result<()> {
    if !outflow.is_positive() {
        return Ok(());
    }
    let before = ctx
        .balance_total(engine::cash::REGISTER, &holder.cash_filter())?
        .amount(CashRecord::F.cur_amount.name())?;
    let after = before - outflow;
    let dims = holder.control_dims();
    // A bank account with «Овердрафт» may go as low as minus its limit (the same floor as the
    // engine's check after posting, `engine::cash::overdraft_floor`).
    let floor = Amount::from_scaled(engine::cash::overdraft_floor(ctx, &ctx.org(), &dims)?);
    if after >= floor {
        return Ok(());
    }
    let overdraft = if floor.is_negative() {
        format!(
            "; допустимий від'ємний залишок (овердрафт) — до −{}",
            kernel::format_amount_ua(-floor)
        )
    } else {
        String::new()
    };
    Err(Error::InsufficientStock {
        register: "cash".into(),
        register_label: "Грошові кошти".into(),
        shortages: vec![engine::Shortage {
            key: format!(
                "{} «{}» (залишок {} {}, списується {}){overdraft}",
                holder.kind.label(),
                holder.name,
                kernel::format_amount_ua(before),
                holder.currency,
                kernel::format_amount_ua(outflow)
            ),
            resource: "Сума у валюті рахунку".into(),
            balance: after.to_string(),
            balance_text: kernel::format_amount_ua(after),
            dims,
            document: None,
        }],
    })
}

/// Header fields that identify one bank statement line or one bank payment order. A copy of
/// a document (`doc.copy`) is a new payment, so they are not copied.
pub const STATEMENT_LINE_FIELDS: &[&str] = &["importKey", "extNumber"];

/// `DocumentType::on_copy` of the money documents: drops [`STATEMENT_LINE_FIELDS`].
pub fn clear_statement_line_fields(doc: &mut Document) {
    for f in STATEMENT_LINE_FIELDS {
        doc.header.remove(*f);
    }
}

/// A register balance for a filter at a bound, excluding the movements of `exclude` that fall
/// within the bound. `recalc` uses it to preview posting results (posting itself reads through
/// `PostingCtx`, which already excludes the document).
pub fn balance_excluding(
    ctx: &dyn engine::PostingReads,
    register: &str,
    org: &Id,
    at: MomentBound,
    filter: &DimFilter,
    exclude: AnyDocRef,
) -> Result<RegRow> {
    ctx.balance_total_excluding(register, org, at, filter, &Exclude::recorder(exclude.id()))
}

/// [`balance_excluding`] for the key of the filter, with its first dimension fixed (the
/// counterparty of the settlements): the form preview reads one key, not the whole register. A
/// filter without the first dimension is an internal error.
pub fn key_balance_excluding(
    ctx: &dyn engine::BoundedReads,
    register: &str,
    org: &Id,
    at: MomentBound,
    filter: &DimFilter,
    exclude: AnyDocRef,
) -> Result<RegRow> {
    let def = ctx.app().register_def(register)?;
    let key = engine::registers::RegKey::from_filter(def, filter).ok_or_else(|| {
        Error::internal(format!(
            "залишок регістру «{register}» у формі читається лише за ключем (перший вимір)"
        ))
    })?;
    ctx.key_balance_total_excluding(register, org, at, &key, &Exclude::recorder(exclude.id()))
}

/// The bound a draft would be posted at: before its own moment when it already has a place on
/// the timeline, otherwise the end of its date (a new document gets the next sequence number).
pub fn preview_bound(doc: &Document) -> MomentBound {
    if doc.seq == 0 {
        MomentBound::end_of_day(doc.date)
    } else {
        MomentBound::Before(doc.moment())
    }
}

/// Id of a seeded catalog item by code, when it exists (the core's lookup).
pub use engine::seeding::seeded;

/// The default holder of an organization: the first undeleted item by code, preferring hryvnia
/// current accounts.
///
/// The organization's holders are read as a bounded page: the whole catalog of the organization or
/// an error.
pub fn default_holder(
    ctx: &dyn engine::BoundedReads,
    kind: HolderKind,
    org: &Id,
) -> Result<Option<Id>> {
    let mut items: Vec<CatalogItem> = ctx.catalog_items_page(kind.catalog(), Some(org))?;
    items.sort_by(|a, b| a.code.cmp(&b.code));
    let uah = ctx
        .catalog_by_code("currency", engine::info::UAH)?
        .map(|c| c.id);
    // The kind of card that holds a damaged value, in the genitive, for the message of [`in_card`].
    let card = match kind {
        HolderKind::Bank => "банківського рахунку",
        HolderKind::Cash => "каси",
    };
    let rank = |i: &CatalogItem| -> Result<u8> {
        let currency = match kind {
            HolderKind::Bank => i.data.read(BankAccountData::F.currency),
            HolderKind::Cash => i.data.read(CashDeskData::F.currency),
        }
        .map_err(|e| in_card(card, &i.name, e))?;
        let is_uah = currency.map(|c| c.id()) == uah;
        let is_current = kind == HolderKind::Cash
            || i.data
                .read(BankAccountData::F.kind)
                .map_err(|e| in_card(card, &i.name, e))?
                == Some(BankAccountKind::Current);
        Ok(match (is_current, is_uah) {
            (true, true) => 0,
            (true, false) => 1,
            (false, true) => 2,
            (false, false) => 3,
        })
    };
    let mut best: Option<(u8, Id)> = None;
    for i in &items {
        let r = rank(i)?;
        if best.is_none_or(|(b, _)| r < b) {
            best = Some((r, i.id));
        }
    }
    Ok(best.map(|(_, id)| id))
}
