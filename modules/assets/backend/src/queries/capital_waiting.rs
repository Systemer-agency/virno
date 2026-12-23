//! Capital investments waiting for commissioning longer than a number of days: the single rule
//! behind the signal «Не введено в експлуатацію» ([`crate::review`]) and behind the filter «Лише не
//! введені в експлуатацію довше, ніж задано в налаштуваннях» of «Відомість необоротних активів»,
//! which the signal opens.
//!
//! An object counts when:
//!
//! * its account of capital investments is 152, 153 or 154 (Інструкція № 291 рах. 15), not 151
//!   «Капітальне будівництво»: construction lasts for years, so a long balance there is no sign of
//!   a forgotten act;
//! * it is not commissioned: it is on the list under its account 15x ([`state::standing`]: not in
//!   use, no cost and no depreciation on 10–12 and 13, not held for sale); the costs of an
//!   improvement of an object in use are not counted here (the rule
//!   `assets.capital_investment_cleared` and the preview of the depreciation report them);
//! * the first debit of that account under the object is more than `days` days before today.
//!
//! No law sets a term for the commissioning: depreciation begins with the month after the one in
//! which the object became fit for use (НП(С)БО 7 п. 29), so a forgotten act understates the
//! expenses, but installation may take months. The number of days is a setting of the program
//! (typically 30), not a norm. Nothing is written or changed: the rule only reads.

use engine::acc;
use engine::assets::FixedAsset;
use engine::prelude::*;
use engine::typed::Ref;
use kernel::Days;

use crate::model::{AssetCard, CATALOG};
use crate::queries::state::{self, Standing};

/// The accounts of the capital investments the rule looks at: 152, 153, 154 (not 151).
const ACCOUNTS: [&str; 3] = [
    acc::FIXED_ASSET_ACQUISITION.code(),
    acc::OTHER_TANGIBLE_ASSET_ACQUISITION.code(),
    acc::INTANGIBLE_ASSET_ACQUISITION.code(),
];

/// An object waiting for the commissioning.
#[derive(Debug, Clone, PartialEq)]
pub struct Waiting {
    pub asset: Ref<FixedAsset>,
    /// Its account of the capital investments (152, 153, 154).
    pub account: String,
    /// The first debit of the account under the object.
    pub since: Date,
    /// The balance of the account under the object today.
    pub amount: Amount,
}

/// The objects of `org` waiting for the commissioning on `today` more than `days` days, the
/// oldest first.
pub fn waiting(ctx: &ReadCtx<'_>, org: &Id, today: Date, days: Days) -> Result<Vec<Waiting>> {
    let at = MomentBound::end_of_day(today);
    let mut out = Vec::new();
    // Only objects with a debit balance on these accounts: one query per account, not per card (a
    // LIGHT signal, recounted at every refresh of the page).
    for account in ACCOUNTS {
        for row in ctx.account_balance(org, &AccountQuery::new(account).by_subconto(1), at)? {
            let what = "аналітика «Основний засіб» рахунку";
            let Some(asset) =
                engine::stored_id(row.sub[0].as_deref(), what)?.map(Ref::<FixedAsset>::new)
            else {
                continue;
            };
            if !row.net().is_positive() {
                continue;
            }
            let item = ctx.catalog_item_of(CATALOG, &asset.id())?;
            // The error names a card that cannot be read, so it is never counted as put into use.
            let card = AssetCard::parse(&item)?;
            // A balance on an account other than the card's account of capital investments (a
            // manual entry) stays where the list puts it.
            if card.class.capital_account.code() != account {
                continue;
            }
            let b = state::balances(ctx, org, &card, at)?;
            let usage = state::usage(ctx, org, card.id, at)?;
            if state::standing(&usage, &b) != Standing::Capital || !b.capital.is_positive() {
                continue;
            }
            let Some(since) = first_debit(ctx, org, account, card.id, today)? else {
                continue;
            };
            // 20.03 − 15.01 = 64 days > 30, so it counts; at exactly 30 days it does not yet.
            if (today - since).num_days() <= days.get() {
                continue;
            }
            out.push(Waiting {
                asset: card.id,
                account: account.to_string(),
                since,
                amount: b.capital,
            });
        }
    }
    out.sort_by_key(|w| (w.since, w.asset.id()));
    Ok(out)
}

/// The date of the first debit of `account` under `asset` through `today`.
fn first_debit(
    ctx: &ReadCtx<'_>,
    org: &Id,
    account: &str,
    asset: Ref<FixedAsset>,
    today: Date,
) -> Result<Option<Date>> {
    let id = asset.id().to_string();
    Ok(ctx
        .gl_entries(&EntryQuery {
            org: Some(*org),
            to: Some(today),
            account: Some(account.to_string()),
            sub_filter: [Some(id.clone()), None, None],
            ..Default::default()
        })?
        .into_iter()
        .find(|e| {
            e.entry.dr.starts_with(account)
                && e.entry.dr_sub[0].as_deref() == Some(id.as_str())
                && e.entry.amount.is_positive()
        })
        .map(|e| e.moment.date))
}
