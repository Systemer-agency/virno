//! «Вид залишку ПДВ» is the third analytics of 643 «Податкові зобов'язання» (by design).
//!
//! **Why.** Besides the VAT of an advance received (Інструкція № 291, субрах. 643), the debit of
//! 643 legally holds the VAT of a decrease of the compensation that waits for the registration of
//! its adjustment (ПКУ пп. 192.1.1, останній абзац: the supplier reduces the liabilities only after
//! the registration) and the VAT of the goods handed to a commission agent before the agent's
//! report (пп. «е» пп. 14.1.191, п. 187.1 ПКУ: the transfer is a supply, and the revenue comes with
//! the report). The analytics of an account are up to the enterprise (І291 розд. I: «Порядок
//! ведення аналітичного обліку … встановлюється підприємством»), so the single sub-account 643
//! keeps a third subconto, the kind of the balance, after the counterparty and the contract. The
//! balance in the ОСВ and in the card of 643 is broken down by it, the VAT control rule compares
//! each kind with its own part, and the sign rule of the core judges each kind (an active account:
//! a debit balance per (counterparty, contract, kind)).
//!
//! | code | name | closes |
//! |---|---|---|
//! | [`Kind643::Advance`] | ПДВ авансу | the shipment that offsets the advance (Дт 70х Кт 643); a refund of the advance moves it to «зменшення» |
//! | [`Kind643::PendingAdjustment`] | Зменшення, що чекає реєстрації РК | the registered adjustment (Дт 641 Кт 643); one past its term: Дт 949 Кт 643 |
//! | [`Kind643::Consignment`] | Товари в комісіонера | the report of the agent (Дт 70х Кт 643); a return from the agent or a sale below the price of the transfer moves it to «зменшення» |
//! | [`Kind643::Undefined`] | Не визначено | the kind of the entry sides of the switched-off scheme «через податкову накладну» ([`tax_invoice_scheme_kind`]); the VAT control warns and names the manual operation that moves it |
//!
//! The core's catalog seeder creates the items in every database ([`ensure_items`],
//! `engine.catalogs`).

use kernel::{Amount, Id};
use serde_json::Value;

use crate::accounting::catalogs::Predefined;
use crate::accounting::chart::acc;
use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::gl::GlEntry;
use crate::posting::PostingReads;
use crate::typed::{Kind, Ref};

/// The code of the catalog «Вид залишку ПДВ» and of the subconto kind.
pub const VAT_BALANCE_KIND: &str = "vat_balance_kind";

crate::catalog_kind!(
    /// «Вид залишку ПДВ» — the third analytics of 643.
    pub VatBalanceKind = VAT_BALANCE_KIND
);

/// The kind of a balance on 643 (the items of [`VatBalanceKind`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind643 {
    /// «ПДВ авансу»: the liabilities charged on a payment received (п. 187.1 «а» ПКУ) for which the
    /// supply has not taken place.
    Advance,
    /// «Зменшення, що чекає реєстрації РК»: the VAT of a decrease of the compensation (a return, a
    /// lower price, a refunded advance, a returned part of the minimum base) that the liabilities
    /// may not be reduced by before the adjustment is registered (пп. 192.1.1 ПКУ, останній абзац).
    PendingAdjustment,
    /// «Товари в комісіонера»: the liabilities of a transfer on commission (пп. «е» пп. 14.1.191,
    /// п. 187.1 «б» ПКУ) whose revenue is not recognized yet.
    Consignment,
    /// «Не визначено»: an entry of a 0.15.0 database whose kind the upgrade could not determine.
    Undefined,
}

impl Kind643 {
    /// Every kind, in the order of the catalog.
    pub const ALL: [Kind643; 4] = [
        Kind643::Advance,
        Kind643::PendingAdjustment,
        Kind643::Consignment,
        Kind643::Undefined,
    ];

    /// The position of the kind in [`Kind643::ALL`] (an index of a table by kind).
    pub const fn index(self) -> usize {
        match self {
            Kind643::Advance => 0,
            Kind643::PendingAdjustment => 1,
            Kind643::Consignment => 2,
            Kind643::Undefined => 3,
        }
    }

    /// The item code.
    pub const fn code(self) -> &'static str {
        match self {
            Kind643::Advance => "advance",
            Kind643::PendingAdjustment => "pending_adjustment",
            Kind643::Consignment => "goods_at_agent",
            Kind643::Undefined => "undefined",
        }
    }

    /// The item name, as the accountant reads it.
    pub const fn label(self) -> &'static str {
        match self {
            Kind643::Advance => "ПДВ авансу",
            Kind643::PendingAdjustment => "Зменшення, що чекає реєстрації РК",
            Kind643::Consignment => "Товари в комісіонера",
            Kind643::Undefined => "Не визначено",
        }
    }

    /// The predefined item.
    pub const fn item(self) -> Predefined<VatBalanceKind> {
        Predefined::new(self.code())
    }

    /// The kind for a code of the catalog.
    pub fn of_code(code: &str) -> Option<Kind643> {
        Kind643::ALL.into_iter().find(|k| k.code() == code)
    }
}

/// The predefined items of «Вид залишку ПДВ».
impl VatBalanceKind {
    pub const ADVANCE: Predefined<VatBalanceKind> = Kind643::Advance.item();
    pub const PENDING_ADJUSTMENT: Predefined<VatBalanceKind> = Kind643::PendingAdjustment.item();
    pub const CONSIGNMENT: Predefined<VatBalanceKind> = Kind643::Consignment.item();
    pub const UNDEFINED: Predefined<VatBalanceKind> = Kind643::Undefined.item();
}

/// The typed reference to the item of a kind; an error in a database without it (the catalog seeder
/// creates the items in every database, [`ensure_items`]).
pub fn kind_ref(ctx: &dyn engine::BoundedReads, kind: Kind643) -> Result<Ref<VatBalanceKind>> {
    kind.item().find(ctx)?.ok_or_else(|| {
        Error::internal(format!(
            "у базі немає елемента «{}» довідника «Вид залишку ПДВ»: відкрийте базу програмою, щоб вона оновила дані",
            kind.label()
        ))
    })
}

/// The kind of an entry of 643 that only the switched-off scheme «через податкову накладну» writes
/// ([`super::liability::Scheme::TaxInvoice`]: a liability waits on the credit of 643 for its tax
/// invoice, for a shipment, a minimum base, compensating liabilities or a tax invoice of type 14).
/// The scheme has no separate kind, since «ПЗ, що чекають податкової накладної» would be a
/// technical value without the sign rule, so the kind is «не визначено» **(unverified**, чи
/// перемикач ще потрібен за першою подією**)**. Under the scheme in force these sides go to 641
/// (`liability::direct`) or are not written.
pub fn tax_invoice_scheme_kind(ctx: &dyn PostingReads) -> Result<Ref<VatBalanceKind>> {
    kind_ref(ctx, Kind643::Undefined)
}

/// The id of the item of a kind, as subconto text.
pub fn kind_id(ctx: &dyn engine::BoundedReads, kind: Kind643) -> Result<String> {
    Ok(kind_ref(ctx, kind)?.id().to_string())
}

/// The kind that a subconto id names (`None` if it is not an item of the catalog).
pub fn kind_of_id(ctx: &dyn engine::BoundedReads, id: &str) -> Result<Option<Kind643>> {
    let Ok(id) = Id::parse(id) else {
        return Ok(None);
    };
    Ok(ctx
        .catalog_item_opt(&id)?
        .filter(|i| i.catalog_type == VAT_BALANCE_KIND)
        .and_then(|i| Kind643::of_code(&i.code)))
}

/// The subconto of a side of 643: the counterparty, the contract and the id of the kind.
pub fn subs(counterparty: impl ToString, contract: impl ToString, kind: &str) -> [String; 3] {
    [
        counterparty.to_string(),
        contract.to_string(),
        kind.to_string(),
    ]
}

/// The position of the kind on an account (`Some(2)` on 643 and its sub-accounts).
pub fn position(chart: &crate::accounts::Chart, account: &str) -> Option<usize> {
    chart
        .get(account)
        .and_then(|a| a.subconto_index(VAT_BALANCE_KIND))
}

/// The entry with the kind `id` on its side of 643 (the debit when `debit`): the third subconto.
pub fn with_kind(mut entry: GlEntry, debit: bool, id: &str) -> GlEntry {
    let sub = if debit {
        &mut entry.dr_sub
    } else {
        &mut entry.cr_sub
    };
    sub[2] = Some(id.to_string());
    entry
}

/// The entry that moves a contract's VAT `vat` from the kind `from` to `to` on 643 (Дт 643 [to] Кт
/// 643 [from]): the amounts on 641 and 70х and the balance of 643 stay, and only the kind changes.
/// This covers a refund of an advance (`Advance → PendingAdjustment`), a transfer on commission
/// against an advance of the agent (`Advance → Consignment`), and a return from the agent or a sale
/// below the price of the transfer (`Consignment → PendingAdjustment`). `None` for a zero amount.
pub fn transition(
    ctx: &dyn crate::posting::BoundedReads,
    parties: [Option<String>; 2],
    from: Kind643,
    to: Kind643,
    vat: Amount,
    content: impl Into<String>,
) -> Result<Option<GlEntry>> {
    if vat.is_zero() || from == to {
        return Ok(None);
    }
    let [cp, contract] = parties;
    let mut e = GlEntry::between(
        acc::TAX_LIABILITIES.account(),
        acc::TAX_LIABILITIES.account(),
        vat,
    )
    .content(content);
    e.dr_sub = [cp.clone(), contract.clone(), Some(kind_id(ctx, to)?)];
    e.cr_sub = [cp, contract, Some(kind_id(ctx, from)?)];
    Ok(Some(e))
}

/// The balance of one kind of 643 of a contract (debit − credit) before `before`.
pub fn kind_balance(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    counterparty: &str,
    contract: &str,
    kind: Kind643,
    before: kernel::MomentBound,
) -> Result<Amount> {
    // The counterparty is the first subconto of 643: one object (bounded).
    ctx.account_net_of(
        org,
        &crate::gl::SubcontoKey::new(acc::TAX_LIABILITIES.code(), counterparty)
            .sub2(contract)
            .sub3(kind_id(ctx, kind)?),
        before,
    )
}

/// Whether an account is a revenue (70х) or other income (71х) account: the other side of a
/// shipment that closes the VAT of an advance (Кт 643) or of a decrease (Дт 643 Кт 70х).
fn income(account: &str) -> bool {
    account.starts_with(crate::acc::SALES_REVENUE.code())
        || account.starts_with(crate::acc::OTHER_OPERATING_INCOME.code())
}

/// The kind that a side of 643 takes when nothing else names it: in a manual operation or a row of
/// the opening balances. The account of the other side decides first: a decrease of a revenue (Дт
/// 643 Кт 70х / 71х), a returned part of the minimum base (Дт 643 Кт 949) and a write-off of an
/// adjustment past its term (Дт 949 Кт 643) are «зменшення». Next comes the contract: the kind a
/// module gives its contracts (a commission agent: «товари в комісіонера»,
/// `ports::VatLiabilityExplainer::default_643_kind`). Otherwise it is «ПДВ авансу», following what
/// Інструкція № 291 says about 643. The accountant may change it.
pub fn default_kind(
    ctx: &dyn engine::BoundedReads,
    debit: bool,
    other: &str,
    contract: Option<&Id>,
) -> Result<Kind643> {
    if (debit && (income(other) || other.starts_with("949")))
        || (!debit && other.starts_with("949"))
    {
        return Ok(Kind643::PendingAdjustment);
    }
    if let Some(contract) = contract {
        for port in ctx
            .app()
            .contributions::<dyn crate::accounting::ports::VatLiabilityExplainer>()
        {
            if let Some(k) = port.item().default_643_kind(ctx, contract)? {
                return Ok(k);
            }
        }
    }
    Ok(Kind643::Advance)
}

/// Fills a blank kind of a side on 643 (an account with the analytics «Вид залишку ПДВ») with
/// [`default_kind`] in a manual operation or a row of «Залишки по рахунках» of the opening
/// balances; the accountant sees it and may change it. `subs` are the values of the side, `other`
/// is the account of the other side. Returns whether the subconto changed.
pub fn fill_default(
    ctx: &dyn engine::posting::BoundedReads,
    chart: &crate::accounts::Chart,
    account: &str,
    debit: bool,
    other: &str,
    subs: &mut [Option<String>; 3],
) -> Result<bool> {
    let Some(pos) = position(chart, account) else {
        return Ok(false);
    };
    if subs[pos].as_deref().is_some_and(|s| !s.is_empty()) {
        return Ok(false);
    }
    let contract = match chart
        .get(account)
        .and_then(|a| a.subconto_index(<crate::accounting::kinds::Contract as Kind>::CODE))
        .and_then(|i| subs[i].as_deref())
    {
        Some(s) => Some(Id::parse(s)?),
        None => None,
    };
    let kind = default_kind(ctx, debit, other, contract.as_ref())?;
    subs[pos] = Some(kind_id(ctx, kind)?);
    Ok(true)
}

/// Creates the «Вид залишку ПДВ» items (idempotent), as part of the core's catalog seeder
/// (`engine.catalogs`).
pub(crate) fn ensure_items(ctx: &mut WriteCtx<'_>) -> Result<()> {
    for k in Kind643::ALL {
        crate::accounting::seeding::ensure_catalog_item(
            ctx,
            VAT_BALANCE_KIND,
            k.code(),
            k.label(),
            Value::Object(serde_json::Map::new()),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_codes_name_the_kinds() {
        for k in Kind643::ALL {
            assert_eq!(Kind643::of_code(k.code()), Some(k));
        }
        assert_eq!(Kind643::of_code("trade"), None);
    }

    #[test]
    fn the_income_accounts() {
        assert!(income("702") && income("704") && income("712"));
        assert!(!income("641") && !income("949"));
    }
}
