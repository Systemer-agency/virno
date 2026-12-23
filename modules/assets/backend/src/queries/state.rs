//! State of an asset read from the ledger and the module registers at a bound: its usage
//! ([`usage`]: registers `assets.in_use`, `assets.held_for_sale`), the suspension of its
//! depreciation ([`suspension`], [`paused_months`]: `assets.suspended`), its balances ([`balances`]:
//! the asset account, the accumulated depreciation, capital investments, 286 and the register
//! `assets.tax_depreciation`) and its output (`assets.output`).

use engine::assets::FixedAsset;
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};
use kernel::BookCost;

use crate::domain::accrual::Balances;
use crate::model::AssetCard;
use crate::model::accounts::HELD_ACCOUNT;
use crate::registers::assets_in_use::InUseAttrs;
use crate::registers::{
    HeldRecord, InUseRecord, OutputRecord, SuspendedAttrs, SuspendedRecord, TaxRecord,
};

/// Usage status of an asset at a bound.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Usage {
    pub in_use: bool,
    /// Commissioning date (for opening balances: the date entered in the document).
    pub commissioned_on: Option<Date>,
    /// Document that put the asset into use.
    pub commissioned_by: Option<Id>,
    /// Date and document of the reclassification to assets held for sale (П(С)БО 27), set while the
    /// asset is held for sale: it is not in use and not depreciated, but it stays on the balance
    /// sheet (account 286) until it is sold.
    pub held_for_sale: Option<(Date, Id)>,
    /// Date and document of the disposal, if the asset was disposed after commissioning.
    pub disposed: Option<(Date, Id)>,
}

impl Usage {
    /// Whether the asset is still recognized: in use or held for sale.
    pub fn on_balance(&self) -> bool {
        self.in_use || self.held_for_sale.is_some()
    }
}

/// The position of an asset at a bound: the single classification that both «Відомість необоротних
/// активів» ([`crate::reports::asset_list`]) and the signal «Не введено в експлуатацію»
/// ([`crate::queries::capital_waiting`]) use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// Held for sale (П(С)БО 27): under 286 at its carrying amount.
    Held,
    /// Commissioned: in use, or with a cost or an accumulated depreciation on its accounts.
    Commissioned,
    /// Capital investments of its account 15x, not commissioned yet (Інструкція № 291 рах. 15).
    Capital,
    /// Nothing of it on the balance sheet.
    Gone,
}

/// Classifies an asset with `usage` and balances `b`.
pub fn standing(usage: &Usage, b: &Balances) -> Standing {
    if usage.held_for_sale.is_some() || !b.held_for_sale.is_zero() {
        Standing::Held
    } else if usage.in_use || !b.cost.is_zero() || !b.accumulated.is_zero() {
        Standing::Commissioned
    } else if !b.capital.is_zero() {
        Standing::Capital
    } else {
        Standing::Gone
    }
}

/// Usage of an asset at a bound.
pub fn usage(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    asset: Ref<FixedAsset>,
    at: MomentBound,
) -> Result<Usage> {
    // The movements of the asset: the asset is the first dimension of both registers (a bounded
    // read of one key).
    let query =
        |register: &str| ctx.key_movements(register, org, &RegKey::of(asset.id()), None, Some(at));
    let mut moves: Vec<(bool, StoredMovement)> = query(InUseRecord::CODE)?
        .into_iter()
        .map(|m| (false, m))
        .chain(query(HeldRecord::CODE)?.into_iter().map(|m| (true, m)))
        .collect();
    // A reclassification writes `assets.in_use −1` and then `assets.held_for_sale +1`: the
    // timeline order (moment, then line) keeps them in that order.
    moves.sort_by_key(|(held, m)| (m.moment, m.line_no, *held));
    let mut u = Usage::default();
    let (mut count, mut held_count) = (0i64, 0i64);
    for (held, m) in &moves {
        // Both registers count objects (`InUseRecord::count`, `HeldRecord::count`).
        let delta = i64::from(m.sign) * m.row.int(InUseRecord::F.count.name())?;
        if *held {
            held_count += delta;
            if m.sign > 0 {
                u.held_for_sale = Some((m.moment.date, m.recorder_id));
                u.disposed = None;
            } else {
                u.held_for_sale = None;
                u.disposed = Some((m.moment.date, m.recorder_id));
            }
            continue;
        }
        count += delta;
        if m.sign > 0 {
            // saturate: the attributes of a movement of an older format carry no date: the date of the movement
            let on = InUseAttrs::date_of(m.attrs.as_ref()).unwrap_or(m.moment.date);
            u.commissioned_on = Some(on);
            u.commissioned_by = Some(m.recorder_id);
            u.held_for_sale = None;
            u.disposed = None;
        } else {
            u.disposed = Some((m.moment.date, m.recorder_id));
        }
    }
    u.in_use = count > 0;
    if held_count <= 0 {
        u.held_for_sale = None;
    }
    Ok(u)
}

/// A bound after every movement (the current state of an asset regardless of dates).
pub fn far_future() -> MomentBound {
    MomentBound::end_of_day(kernel::dates::OPEN_END)
}

/// Assets held for sale at a bound.
pub fn assets_held_for_sale(
    ctx: &dyn PostingReads,
    org: &Id,
    at: MomentBound,
) -> Result<Vec<Ref<FixedAsset>>> {
    let f = HeldRecord::F;
    Ok(ctx
        .balance(
            HeldRecord::CODE,
            org,
            at,
            &DimFilter::new(),
            &[f.asset.name()],
        )?
        .iter()
        .map(HeldRecord::from_reg_row)
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .filter(|r| r.count > 0)
        .map(|r| r.asset)
        .collect())
}

/// Whether an asset has ever been put into use (any movement of `assets.in_use`).
pub fn ever_in_use(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    asset: Ref<FixedAsset>,
) -> Result<bool> {
    Ok(!ctx
        .key_movements(InUseRecord::CODE, org, &RegKey::of(asset.id()), None, None)?
        .is_empty())
}

/// Assets in use at a bound.
pub fn assets_in_use(
    ctx: &dyn PostingReads,
    org: &Id,
    at: MomentBound,
) -> Result<Vec<Ref<FixedAsset>>> {
    let f = InUseRecord::F;
    Ok(ctx
        .balance(
            InUseRecord::CODE,
            org,
            at,
            &DimFilter::new(),
            &[f.asset.name()],
        )?
        .iter()
        .map(InUseRecord::from_reg_row)
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .filter(|r| r.count > 0)
        .map(|r| r.asset)
        .collect())
}

/// Balances of an asset at a bound.
pub fn balances(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    card: &AssetCard,
    at: MomentBound,
) -> Result<Balances> {
    // The asset is the first subconto of its accounts and the first dimension of the tax register:
    // bounded reads of one key.
    let net = |account: &str| ctx.account_net_of(org, &SubcontoKey::new(account, card.id.id()), at);
    let tax = ctx.key_balance_total(TaxRecord::CODE, org, at, &RegKey::of(card.id.id()))?;
    let f = TaxRecord::F;
    Ok(Balances {
        cost: net(card.account.code())?,
        accumulated: -net(card.class.depreciation_account.code())?,
        capital: net(card.class.capital_account.code())?,
        held_for_sale: net(HELD_ACCOUNT.code())?,
        tax_cost: tax.amount(f.cost.name())?,
        tax_accumulated: tax.amount(f.amount.name())?,
        held_book: BookCost::new(tax.amount(f.book.name())?),
    })
}

/// Cumulative output of an asset through a bound.
pub fn cumulative_output(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    asset: Ref<FixedAsset>,
    at: MomentBound,
) -> Result<Qty> {
    // The asset is the first dimension of the register: a bounded read of one key.
    let moves = ctx.key_movements(
        OutputRecord::CODE,
        org,
        &RegKey::of(asset.id()),
        None,
        Some(at),
    )?;
    moves
        .iter()
        .map(|m| {
            let q = m.row.qty(OutputRecord::F.qty.name())?;
            Ok(if m.sign < 0 { -q } else { q })
        })
        .sum::<Result<_>>()
}

/// Output of an asset within a period.
pub fn period_output(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    asset: Ref<FixedAsset>,
    period: Period,
) -> Result<Qty> {
    let all = cumulative_output(ctx, org, asset, MomentBound::end_of_day(period.last_day()))?;
    let before = cumulative_output(
        ctx,
        org,
        asset,
        MomentBound::start_of_day(period.first_day()),
    )?;
    Ok(all - before)
}

/// A suspension of the depreciation of an asset (`assets.suspended`): from the day it was sent to
/// reconstruction or conservation until the day it was fit for use again (`None` if still
/// suspended), with the document and the code of its kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suspension {
    pub from: Date,
    pub to: Option<Date>,
    pub document: Id,
    pub kind: String,
}

/// The suspensions of an asset through a bound, oldest first.
pub fn suspensions(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    asset: Ref<FixedAsset>,
    at: MomentBound,
) -> Result<Vec<Suspension>> {
    // The asset is the first dimension of the register: a bounded read of one key.
    let mut moves = ctx.key_movements(
        SuspendedRecord::CODE,
        org,
        &RegKey::of(asset.id()),
        None,
        Some(at),
    )?;
    moves.sort_by_key(|m| (m.moment, m.line_no));
    let mut out: Vec<Suspension> = Vec::new();
    for m in &moves {
        if m.sign > 0 {
            out.push(Suspension {
                from: m.moment.date,
                to: None,
                document: m.recorder_id,
                // saturate: a suspension without its kind (malformed attributes) is still one
                kind: SuspendedAttrs::kind_of(m.attrs.as_ref()).unwrap_or_default(),
            });
        } else if let Some(open) = out.iter_mut().rev().find(|s| s.to.is_none()) {
            open.to = Some(m.moment.date);
        }
    }
    Ok(out)
}

/// The suspension of an asset in force at a bound (`None` if the asset is not suspended).
pub fn suspension(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    asset: Ref<FixedAsset>,
    at: MomentBound,
) -> Result<Option<Suspension>> {
    Ok(suspensions(ctx, org, asset, at)?
        .into_iter()
        .rev()
        .find(|s| s.to.is_none()))
}

/// The months through `through` (seen at `at`) in which the depreciation of an asset is paused,
/// that is, the months the asset enters already suspended. Under НП(С)БО 7 п. 29 абз. 4,
/// depreciation stops «починаючи з місяця, наступного за місяцем … переведення його на
/// реконструкцію, модернізацію, добудову, дообладнання, консервацію»; under абз. 3, it starts again
/// from the month after the one in which the asset became fit for use. Tax depreciation follows
/// (ПКУ пп. 138.3.1 абз. 1, 3).
pub fn paused_months(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    asset: Ref<FixedAsset>,
    through: Period,
    at: MomentBound,
) -> Result<std::collections::BTreeSet<Period>> {
    let mut out = std::collections::BTreeSet::new();
    for s in suspensions(ctx, org, asset, at)? {
        // A month counts if the asset is suspended at its start: sent before the first day and back
        // on that day or later (a return on the first day of a month takes effect after the start).
        let mut p = Period::of(s.from).next();
        while p <= through && s.to.is_none_or(|to| to >= p.first_day()) {
            out.insert(p);
            p = p.next();
        }
    }
    Ok(out)
}
