//! The opening balance of 471 «Забезпечення виплат відпусток» in the «Нове підприємство» wizard.
//! The «Інші залишки» row of 471 holds its credit balance and «у т. ч. ЄСВ»: the ESV part, taken
//! from the act of inventory of the previous program's provision (НП(С)БО 11 п. 13 абз. 2;
//! Положення № 879 розд. III п. 8.2: the program does not calculate it). The module posts the two
//! parts of the provision the way its own entries do, with the analytics of the 471 side chosen by
//! [`reserve_side`]: the vacation pay (`salary`) on the rest, the ESV (`esv`) on that part; a zero
//! part is not written. «У т. ч. ЄСВ» has no default: blank is not 0, so the program does not guess
//! the split for the accountant. A value above the balance is rejected as an error of the field.

use engine::policy::PolicySection;
use engine::prelude::*;
use engine::typed::{DocFields, TypedRow};
use engine::{OpeningAccountOffer, SetupDraft, SetupState, SetupStep};
use serde_json::{Map, Value, json};

use crate::model::policy::PayrollPolicy;
use crate::payroll::closing::payroll_vacation_reserve::{ReservePart, reserve_side};

/// A draft's «Інші залишки» row as the module reads it.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ReserveOpeningRow {
    #[field(label = "Рахунок")]
    pub account: Option<String>,
    #[field(label = "Дебет")]
    pub dr: Option<Amount>,
    #[field(label = "Кредит")]
    pub cr: Option<Amount>,
    /// The ESV part of the credit balance of 471; blank if not entered.
    #[field(label = "у т. ч. ЄСВ")]
    pub esv: Option<Amount>,
}

/// See the module documentation.
pub struct VacationReserveOpening;

impl SetupStep for VacationReserveOpening {
    fn code(&self) -> &str {
        "payroll.vacation_reserve_opening"
    }

    /// Nothing to run: the core calls on the module while it writes the balances (60).
    fn order(&self) -> u32 {
        61
    }

    fn run(&self, _: &mut WriteCtx<'_>, _: &SetupDraft, _: &mut SetupState) -> Result<()> {
        Ok(())
    }

    /// 471 on «Капітал і інше» while the vacation reserve of the policy is on, its row asking
    /// «у т. ч. ЄСВ» (`setup.balanceTables.get`).
    fn opening_account_offer(&self) -> Option<OpeningAccountOffer> {
        let f = ReserveOpeningRow::F;
        Some(OpeningAccountOffer {
            account: engine::acc::VACATION_PROVISION.code(),
            fields: vec![(f.esv.name(), f.esv.label())],
            policy_option: Some(format!(
                "{}.{}",
                PayrollPolicy::KEY,
                PayrollPolicy::F.vacation_reserve.name()
            )),
        })
    }

    fn opening_account_rows(
        &self,
        ctx: &dyn PostingReads,
        row: &Map<String, Value>,
        path: &str,
    ) -> Result<Option<Vec<Map<String, Value>>>> {
        let f = ReserveOpeningRow::F;
        let account = engine::acc::VACATION_PROVISION.code();
        if row.read(f.account)?.as_deref() != Some(account) {
            return Ok(None);
        }
        let field = format!("{path}.{}", f.esv.name());
        let esv = row.read(f.esv)?;
        let Some(cr) = row.read(f.cr)?.filter(|cr| !cr.is_zero()) else {
            // A debit balance of 471 (or none): the parts are of the credit balance only.
            if esv.is_some_and(|e| !e.is_zero()) {
                return Err(Error::field(field, "ЄСВ — частина кредитового залишку 471"));
            }
            return Ok(None);
        };
        let Some(esv) = esv else {
            return Err(Error::field(
                field,
                "Вкажіть ЄСВ у залишку (з акта інвентаризації); немає — 0",
            ));
        };
        if esv.is_negative() || esv > cr {
            return Err(Error::field(
                field,
                format!(
                    "ЄСВ {} більший за залишок {}",
                    kernel::format_amount_ua(esv),
                    kernel::format_amount_ua(cr)
                ),
            ));
        }
        let chart = ctx.chart()?;
        let mut rows = Vec::new();
        for (part, amount) in [(ReservePart::Pay, cr - esv), (ReservePart::Esv, esv)] {
            if amount.is_zero() {
                continue;
            }
            let mut r = Map::new();
            r.insert("account".into(), json!(account));
            r.insert("cr".into(), json!(amount));
            let subs = engine::analytics::resolve::slots_of(
                &chart,
                account,
                &reserve_side(ctx, part)?.pairs(),
            );
            for (i, id) in subs.iter().enumerate() {
                if let Some(id) = id {
                    r.insert(format!("sub{}", i + 1), json!(id));
                }
            }
            rows.push(r);
        }
        Ok(Some(rows))
    }
}
