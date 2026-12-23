//! The register of tax losses by year: the negative object of taxation of previous years still
//! uncovered on 1 January (ПКУ п. 140.4.4), which reduces the object of taxation of the year.
//!
//! * When December of the previous year is closed in the system, the value is computed from that
//!   year: its negative object of taxation plus the part of an older loss a large taxpayer could
//!   not deduct ([`crate::closing::ProfitTaxComputation::loss_carried_forward`]). The computation
//!   reads the ledger, so re-closing the previous year changes it.
//! * Otherwise it is opening data: the value from the declaration for the previous year, entered
//!   with `profitTax.taxLoss.set` (table `pri_closing_tax_losses`). It is part of the inputs
//!   fingerprint of the months of the year, so changing it after a closing makes them
//!   `needs_reclose`.

use engine::prelude::*;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use crate::closing::compute_profit_tax;
use crate::domain::format::money;

/// Where the loss of previous years comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "ClosingLossSource")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LossSource {
    /// No loss of previous years.
    None,
    /// Opening data entered by the accountant.
    Opening,
    /// Computed from the closed previous year.
    PreviousYear,
}

impl LossSource {
    /// Ukrainian explanation for diagnostics.
    pub fn label(self, year: i32) -> String {
        match self {
            LossSource::None => "немає".to_string(),
            LossSource::Opening => "введені залишки".to_string(),
            LossSource::PreviousYear => format!("за результатами закриття {} року", year - 1),
        }
    }
}

/// Loss of previous years not covered on 1 January of a year.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PriorLosses {
    pub amount: Amount,
    pub source: LossSource,
}

/// Whether December of `year` is closed for the organization: its last closing recorded by the
/// closing of the core is done ([`engine::closing::recorded_closed_months`]).
pub fn december_closed(ctx: &ReadCtx<'_>, org: &Id, year: i32) -> Result<bool> {
    let Ok(december) = Period::new(year, 12) else {
        return Ok(false);
    };
    Ok(engine::closing::recorded_closed_months(ctx, org)?.contains(&december))
}

/// Opening value of the loss entered for 1 January of `year`.
pub fn opening_tax_loss(ctx: &ReadCtx<'_>, org: &Id, year: i32) -> Result<Option<Amount>> {
    Ok(ctx
        .own_tables()
        .prepare_cached(
            "SELECT amount FROM pri_closing_tax_losses WHERE org_id = ?1 AND year = ?2",
        )?
        .query_row(rusqlite::params![org, year], |r| r.get::<_, i64>(0))
        .optional()?
        .map(Amount::from_scaled))
}

/// Loss of previous years not covered on 1 January of `year`.
pub fn prior_tax_losses(ctx: &ReadCtx<'_>, org: &Id, year: i32) -> Result<PriorLosses> {
    if december_closed(ctx, org, year - 1)? {
        let december = Period::new(year - 1, 12).map_err(|e| Error::internal(e.to_string()))?;
        let previous = compute_profit_tax(ctx, org, december)?;
        let amount = previous.loss_carried_forward;
        return Ok(PriorLosses {
            amount,
            source: if amount.is_zero() {
                LossSource::None
            } else {
                LossSource::PreviousYear
            },
        });
    }
    Ok(match opening_tax_loss(ctx, org, year)? {
        Some(amount) if !amount.is_zero() => PriorLosses {
            amount,
            source: LossSource::Opening,
        },
        _ => PriorLosses {
            amount: Amount::ZERO,
            source: LossSource::None,
        },
    })
}

engine::receipt! {
    /// What `profitTax.taxLoss.set` wrote: the loss entered on 1 January of `year` (`None` if the
    /// entered value was removed). The state of the register, with the loss carried and deducted,
    /// is computed: the client reads it again with `profitTax.taxLoss.get`.
    #[derive(PartialEq, schemars::JsonSchema)]
    #[schemars(rename = "ClosingTaxLossEntered")]
    pub struct TaxLossEntered {
        pub org: Id,
        pub year: i64,
        /// The loss entered as opening data.
        pub entered: Option<Amount>,
    }
}

/// State of the register for a year (`profitTax.taxLoss.get`).
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ClosingTaxLossState")]
#[serde(rename_all = "camelCase")]
pub struct TaxLossState {
    pub org: Id,
    pub year: i32,
    /// Loss not covered on 1 January of the year.
    pub opening: Amount,
    pub source: LossSource,
    /// The opening value can be entered (December of the previous year is not closed).
    pub editable: bool,
    /// Value entered as opening data (also when it is superseded by the previous year).
    pub entered: Option<Amount>,
    /// Large taxpayer: 50% of the loss reduces the result of the year.
    pub large_taxpayer: bool,
    /// Part of the loss that reduces the result of the year (as of the last closed month or the
    /// end of the year).
    pub deducted: Amount,
    /// Loss carried forward to 1 January of the next year, when December is closed.
    pub carried_forward: Option<Amount>,
}

/// State of the register for `year`.
pub fn tax_loss_state(ctx: &ReadCtx<'_>, org: &Id, year: i32) -> Result<TaxLossState> {
    let prior = prior_tax_losses(ctx, org, year)?;
    let december = Period::new(year, 12).map_err(|e| Error::field("year", e.to_string()))?;
    let closed = december_closed(ctx, org, year)?;
    let c = compute_profit_tax(ctx, org, december)?;
    Ok(TaxLossState {
        org: *org,
        year,
        opening: prior.amount,
        source: prior.source,
        editable: !december_closed(ctx, org, year - 1)?,
        entered: opening_tax_loss(ctx, org, year)?,
        large_taxpayer: c.large.large_taxpayer,
        deducted: c.losses_deducted,
        carried_forward: closed.then_some(c.loss_carried_forward),
    })
}

/// Enters (or removes, with zero) the opening loss of previous years on 1 January of `year`.
pub fn set_opening_tax_loss(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    year: i32,
    amount: Amount,
) -> Result<TaxLossEntered> {
    if amount.is_negative() {
        return Err(Error::field(
            "amount",
            "Від'ємне значення об'єкта оподаткування вводиться додатним числом (сума збитку)",
        ));
    }
    if december_closed(ctx, org, year - 1)? {
        return Err(Error::business(format!(
            "Від'ємне значення на 01.01.{year} розраховується автоматично за результатами закриття {} року; щоб змінити його, виправте дані {} року й перезакрийте грудень",
            year - 1,
            year - 1
        )));
    }
    let first_day = Period::new(year, 1)
        .map_err(|e| Error::field("year", e.to_string()))?
        .first_day();
    // `write_own` applies the period lock of the core on 1 January of the year.
    let updated_at = ctx.stamp().to_string();
    let table = crate::model::schema::TAX_LOSSES;
    ctx.write_own(table, Some(org), ChangeFrom::Date(first_day), |conn| {
        if amount.is_zero() {
            conn.execute(
                "DELETE FROM pri_closing_tax_losses WHERE org_id = ?1 AND year = ?2",
                rusqlite::params![org, year],
            )
        } else {
            conn.execute(
                "INSERT INTO pri_closing_tax_losses(org_id, year, amount, updated_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(org_id, year) DO UPDATE SET amount = excluded.amount,
                   updated_at = excluded.updated_at",
                rusqlite::params![org, year, amount.to_scaled(), updated_at],
            )
        }
    })?;
    ctx.notify(engine::audit::AuditEntity::Closing, org, "CHANGED");
    tracing::info!(%org, year, amount = %money(amount), "opening tax loss set");
    Ok(TaxLossEntered {
        org: *org,
        year: i64::from(year),
        entered: (!amount.is_zero()).then_some(amount),
    })
}
