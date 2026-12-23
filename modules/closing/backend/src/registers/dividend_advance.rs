//! The register `closing.dividend_advance` «Авансові внески при виплаті дивідендів» (ПКУ
//! пп. 57.1-1.2) holds the turnovers of the issuer's advance payment of the profit tax:
//!
//! * accrued (`ACCRUED`) by the dividend payment that gives rise to it (the extension
//!   [`crate::extensions::dividend_payment`]: the advance, the excess of the dividends over the
//!   year's object of taxation, line 4 of the appendix АВ, and the base of the advance, line 5);
//! * paid (`PAID`) by «Сплата податків і зборів» of the kind «Авансовий внесок при виплаті
//!   дивідендів» ([`crate::extensions::tax_payment`]); the rule
//!   [`crate::rules::dividend_advance_paid`] requires «до/або одночасно з виплатою дивідендів»
//!   (абз. 3 пп. 57.1-1.2);
//! * credited (`CREDITED`) against the year's profit tax by the closing step `closing.profit_tax`
//!   of the last period of the year (line 16.4.1 of the appendix ЗП, абз. 4); the rest is carried
//!   to the following years (абз. 5; line 16.3 of the next return: the amount accrued less the
//!   amount credited before that year).
//!
//! The ledger does not mirror it: the advance is a payment of the profit tax on 641 (Дт 641 Кт
//! 311), its accrual is the tax of the return (Дт 981 Кт 641), and the credit is a line of the
//! return, not an entry.

use engine::prelude::*;
use engine::typed::{FieldEnum, RegisterRecord};

/// The operation of an advance movement.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AdvanceOp {
    /// Accrued by a payment of dividends (абз. 1 пп. 57.1-1.2).
    #[value(code = "ACCRUED", label = "Нараховано")]
    Accrued,
    /// Paid to the budget («до/або одночасно з виплатою дивідендів», абз. 3).
    #[value(code = "PAID", label = "Сплачено")]
    Paid,
    /// Credited against the profit tax of the year (абз. 4; рядок 16.4.1 додатка ЗП).
    #[value(code = "CREDITED", label = "Зараховано у зменшення податку")]
    Credited,
}

/// A record of `closing.dividend_advance`.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "closing.dividend_advance",
    label = "Авансові внески при виплаті дивідендів",
    turnover
)]
pub struct DividendAdvanceRecord {
    #[dim(label = "Операція")]
    pub operation: AdvanceOp,
    #[resource(label = "Авансовий внесок")]
    pub amount: Amount,
    /// For an accrual: the excess of the dividends over the year's object of taxation (line 4 АВ;
    /// the whole dividends if the tax of the year is not paid).
    #[resource(label = "Перевищення дивідендів над об'єктом оподаткування")]
    pub excess: Amount,
    /// For an accrual: the dividends the advance is levied on (line 5 АВ).
    #[resource(label = "Сума дивідендів, з якої сплачується внесок")]
    pub base: Amount,
}

/// Code of the register.
pub const DIVIDEND_ADVANCE: &str = DividendAdvanceRecord::CODE;

/// The turnovers of the register by operation: (amount, excess, base).
pub type Turnovers = std::collections::BTreeMap<&'static str, (Amount, Amount, Amount)>;

/// Returns the register turnovers of `org` by operation for `from..=to` (from the first movement if
/// `from` is `None`).
pub fn turnovers(
    ctx: &dyn PostingReads,
    org: &Id,
    from: Option<Date>,
    to: Date,
) -> Result<Turnovers> {
    let mut out = Turnovers::new();
    let mut q = MovementQuery::new(DIVIDEND_ADVANCE, *org).through(MomentBound::end_of_day(to));
    if let Some(from) = from {
        q = q.after(MomentBound::start_of_day(from));
    }
    for m in ctx.movements(&q)? {
        let r = DividendAdvanceRecord::from_reg_row(&m.row)?;
        let e = out
            .entry(r.operation.code())
            .or_insert((Amount::ZERO, Amount::ZERO, Amount::ZERO));
        e.0 += r.amount;
        e.1 += r.excess;
        e.2 += r.base;
    }
    Ok(out)
}

/// Registers the register.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.register(DividendAdvanceRecord::register_def());
}
