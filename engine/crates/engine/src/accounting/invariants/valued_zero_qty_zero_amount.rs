//! `<module>.<register>_zero_qty_zero_amount`: a balance of a module's valued register with zero
//! quantity has zero cost. The core derives this «quantity 0 ⇒ amount 0» rule from the declaration
//! of a valued register (`engine::stock::ValuedRegister::zero_rule`), as
//! `engine.stock_zero_qty_zero_amount` does for `stock`.

use serde::Serialize;

use super::links::value;
use chrono::NaiveDate;
use kernel::{Id, MomentBound, Qty};
use serde_json::json;

use crate::accounting::stock::ValuedRegister;
use crate::error::Result;
use crate::platform::integrity::{
    Area, CheckCtx, Finding, Invariant, InvariantKind, RuleDecl, RuleMeta,
};
use crate::platform::ledger::registers::DimFilter;

/// The rule of a valued register: its balance per location and item with quantity 0 has amount 0 at
/// the end of the area. No policy relaxes it, since the register of a module has no negative
/// balance (`RegisterDef::control_negative`).
pub struct ValuedZeroQtyZeroAmount {
    pub valued: ValuedRegister,
    pub decl: RuleDecl,
}

impl Invariant for ValuedZeroQtyZeroAmount {
    fn code(&self) -> &str {
        self.decl.code
    }

    fn label(&self) -> &str {
        self.decl.label
    }

    fn norm(&self) -> &str {
        self.decl.norm
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        (self.decl.meta)(RuleMeta::of(self))
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let v = &self.valued;
        let Ok(def) = ctx.read.app().register_def(v.register) else {
            return Ok(());
        };
        let at = match area.to {
            Some(d) => MomentBound::end_of_day(d),
            None => MomentBound::end_of_day(
                // saturate: the last day of `MAX_YEAR` is a date; the maximum date otherwise
                kernel::dates::year_last_day(kernel::MAX_YEAR).unwrap_or(NaiveDate::MAX),
            ),
        };
        let group: Vec<&str> = v.location.iter().copied().chain([v.item]).collect();
        let rows = ctx
            .read
            .balance(v.register, org, at, &DimFilter::new(), &group)?;
        for r in rows {
            let (qty, amount) = (r.qty(v.qty)?, r.amount(v.amount)?);
            if qty != Qty::ZERO || amount.is_zero() {
                continue;
            }
            let key: serde_json::Map<String, serde_json::Value> = group
                .iter()
                // saturate: a dimension not set in the row is blank
                .map(|d| (d.to_string(), json!(r.dim(d).unwrap_or_default())))
                .collect();
            let names: Vec<String> = group
                .iter()
                .map(|d| {
                    let label = def
                        .dims
                        .iter()
                        .find(|x| x.name == *d)
                        // saturate: a dimension the register does not declare is named by its code
                        .map_or(d.to_string(), |x| x.label.clone());
                    // saturate: a dimension not set in the row is blank
                    format!("{label}: {}", ctx.name(r.dim(d).unwrap_or_default()))
                })
                .collect();
            out.push(
                Finding::new(format!(
                    "Залишок регістру «{}» ({}) має нульову кількість і суму {}",
                    def.label,
                    names.join("; "),
                    kernel::format_amount_ua(amount),
                ))
                .details(value(&ZeroFigures {
                    register: &v.register,
                    key: &key,
                    qty: &qty,
                    amount,
                    at: at.moment().date,
                })),
            );
        }
        Ok(())
    }
}

/// The details of a zero quantity with an amount in a valued register.
#[derive(Serialize)]
struct ZeroFigures<'a, R: Serialize + ?Sized, K: Serialize + ?Sized, Q: Serialize + ?Sized> {
    register: &'a R,
    key: &'a K,
    qty: &'a Q,
    amount: kernel::Amount,
    at: chrono::NaiveDate,
}
