//! The payer's choices for the VAT return of a period: the amount of п. 200¹.3 ПКУ at the filing,
//! the VAT tax debt that the negative value repays (line 20.1, п. 200.4 «а» ПКУ) and the budget
//! refund claimed (line 20.2: to the bank account in 20.2.1, as payment of other taxes in 20.2.2;
//! Д3, п. 200.4 «б», п. 200.7 ПКУ). Stored per organization and month in `pri_vat_return_settings`;
//! a period without settings claims nothing.

use engine::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A refund in payment of another tax (line 20.2.2, table 1 of Д3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VatRefundPayment")]
pub struct RefundPayment {
    /// Item of the catalog «Податки» (its `budgetCode` is the КБК of Д3).
    pub tax: Id,
    /// Account of the Treasury (IBAN).
    pub treasury_account: String,
    pub amount: Amount,
}

/// The settings of the return of a period.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
#[schemars(rename = "VatReturnSettings")]
pub struct ReturnSettings {
    /// The amount of п. 200¹.3 ПКУ at the filing (replaces the simulated СЕА ПДВ).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sea_amount: Option<Amount>,
    /// The tax debt on VAT at the filing (line 20.1 is the lesser of it and line 20).
    pub tax_debt: Amount,
    /// The budget refund to the bank account (line 20.2.1).
    pub refund_to_account: Amount,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refund_bank_account: Option<Id>,
    /// The budget refund in payment of other taxes (line 20.2.2).
    pub refund_payments: Vec<RefundPayment>,
}

impl ReturnSettings {
    /// The amount claimed on line 20.2.2.
    pub fn to_other_taxes(&self) -> Amount {
        self.refund_payments.iter().map(|p| p.amount).sum()
    }

    /// The amount claimed on line 20.2.
    pub fn refund(&self) -> Amount {
        self.refund_to_account + self.to_other_taxes()
    }

    pub fn is_empty(&self) -> bool {
        *self == ReturnSettings::default()
    }
}

/// The settings of `period` (empty when none were saved).
pub fn load(ctx: &dyn engine::BoundedReads, org: &Id, period: Period) -> Result<ReturnSettings> {
    use rusqlite::OptionalExtension;
    let body: Option<String> = ctx
        .own_tables()
        .prepare_cached(
            "SELECT body FROM pri_vat_return_settings WHERE org_id = ?1 AND period = ?2",
        )?
        .query_row(rusqlite::params![org, period.to_string()], |r| r.get(0))
        .optional()?;
    match body {
        Some(b) => serde_json::from_str(&b)
            .map_err(|e| Error::internal(format!("налаштування декларації з ПДВ: {e}"))),
        None => Ok(ReturnSettings::default()),
    }
}

/// Stores the settings of `period` (empty settings delete the row).
pub fn save(ctx: &mut WriteCtx<'_>, org: &Id, period: Period, s: &ReturnSettings) -> Result<()> {
    let body = if s.is_empty() {
        None
    } else {
        Some(
            serde_json::to_string(s)
                .map_err(|e| Error::internal(format!("налаштування декларації з ПДВ: {e}")))?,
        )
    };
    let now = ctx.app().now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
    // The return settings of a period are an input of that period from its first day.
    ctx.write_own(
        crate::model::schema::RETURN_SETTINGS,
        Some(org),
        ChangeFrom::Date(period.first_day()),
        |own| match &body {
            None => own.execute(
                "DELETE FROM pri_vat_return_settings WHERE org_id = ?1 AND period = ?2",
                rusqlite::params![org, period.to_string()],
            ),
            Some(body) => own.execute(
                "INSERT INTO pri_vat_return_settings (org_id, period, body, updated_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (org_id, period) DO UPDATE SET body = excluded.body,
                     updated_at = excluded.updated_at",
                rusqlite::params![org, period.to_string(), body, now],
            ),
        },
    )?;
    ctx.notify(crate::VatEntity::ReturnSettings, *org, "CHANGED");
    Ok(())
}
