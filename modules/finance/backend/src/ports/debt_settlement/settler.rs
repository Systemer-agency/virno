//! One payment under a financial contract: receiving or issuing a loan within its limit, a fee, a
//! lease payment, placing or returning a deposit, or a repayment with interest. A repayment accrues
//! interest up to the payment date first, then covers the interest, then the principal (ЦКУ
//! ст. 534) from 605/606, 611/612 and the contract's account. A settled currency part leaves the
//! contract's register at its book value, while the money moves at the rate of its date. The core's
//! `fx_settlement` calculator (`engine::fx::debt`) books the exchange difference (НП(С)БО 21
//! п. 7–8) from the item's ledger.
//!
//! Amounts are typed. The payment and each of its parts are a [`CurAmount`] in the contract
//! currency (the holder currency, checked by the provider). A balance it settles is a [`Carried`]
//! (owed in the currency, carried in hryvnias). A leg opposite the holder is a [`Valued`]: the
//! payment's hryvnias at its rate, or the book value of a settled part.

use std::cmp::Ordering;

use chrono::NaiveDate;
use engine::acc;
use engine::format;
use engine::kinds::ExpenseItem;
use engine::ports::{Settlement, SettlementLeg, SettlementRequest};
use engine::prelude::*;
use engine::typed::Kind;
use kernel::{CurAmount, Valued};

use super::FinanceOp;
use crate::domain::book_value::Carried;
use crate::model::accounts::{accrual_accounts, is_long_term_account};
use crate::model::at::At;
use crate::model::contract::FinContract;
use crate::model::fin_kind::FinKind;
use crate::model::items::LOAN_FEES_ITEM;
use crate::model::policy::FeeRecognition;
use crate::queries::accrual;
use crate::queries::balances::{debt, gl_net};
use crate::queries::timeline::Timeline;
use crate::registers::{DebtPart, debt_movement};

fn date_ua(d: NaiveDate) -> String {
    kernel::format_date_ua(d)
}

/// The amount field of a money document; payment errors are bound to it.
const AMOUNT: &str = "amount";

/// What a repayment covers.
struct Parts {
    interest: CurAmount,
    /// The book value of the interest paid.
    interest_book: Amount,
    /// Principal by account: (account, the part, its book value in hryvnias).
    principal: Vec<(String, CurAmount, Amount)>,
}

pub(super) struct Settler<'a> {
    pub(super) ctx: &'a dyn BoundedReads,
    pub(super) c: &'a FinContract,
    pub(super) req: &'a SettlementRequest<'a>,
    pub(super) op: FinanceOp,
    pub(super) at: At,
    pub(super) chart: Chart,
}

impl Settler<'_> {
    /// A leg of `cur` opposite the holder, at the payment rate.
    fn leg(
        &self,
        account: &str,
        cur: CurAmount,
        cash_flow: &'static str,
        content: String,
    ) -> Result<SettlementLeg> {
        Ok(SettlementLeg {
            account: account.to_string(),
            subs: self.c.subs(&self.chart, account),
            money: Valued::at(cur, &self.req.rate)?,
            cash_flow,
            content,
        })
    }

    /// The hryvnia amount of `cur` at the payment rate (a hryvnia amount stays as is).
    fn uah(&self, cur: CurAmount) -> Result<Amount> {
        Ok(self.req.rate.convert(cur)?)
    }

    fn date(&self) -> NaiveDate {
        self.req.doc.date
    }

    /// The hryvnia book value of the part `take` of a balance. For a currency balance it is the
    /// part's share; for a hryvnia contract it is the part itself, so the unamortised fee stays on
    /// the contract until the closing amortises it.
    fn book(&self, balance: Carried, take: CurAmount) -> Result<Amount> {
        if self.c.is_foreign() {
            Ok(balance.book_of(take)?)
        } else {
            Ok(take.amount())
        }
    }

    pub(super) fn run(&self) -> Result<Settlement> {
        let c = self.c;
        let amount = self.req.amount;
        let natures = super::natures::part_natures(
            self.op,
            c.kind,
            self.req.nature,
            self.op.incoming(),
            super::natures::LESSOR_REWARD,
        );
        let mut out = Settlement::empty(amount.currency(), natures);
        let account = c.account();
        match (self.op, c.kind) {
            (FinanceOp::Loan | FinanceOp::LoanIssue, _) => {
                // A credit line: the principal outstanding never exceeds the amount of the contract
                // (the limit); what was repaid may be drawn again.
                if c.terms.principal.is_positive() {
                    let p = debt(self.ctx, c, DebtPart::Principal, self.at)?.owed();
                    let o = debt(self.ctx, c, DebtPart::Overdue, self.at)?.owed();
                    let owed = p.checked_add(o)?;
                    let rest = c.terms.principal_cur().checked_sub(owed)?;
                    if amount.checked_cmp(rest)? == Ordering::Greater {
                        return Err(Error::field(
                            AMOUNT,
                            format!(
                                "Сума {} перевищує ліміт за договором {}: заборгованість {}, залишок ліміту {}",
                                format::amount(amount.amount()),
                                format::amount(c.terms.principal),
                                format::amount(owed.amount()),
                                format::amount(rest.amount().max_of(Amount::ZERO))
                            ),
                        ));
                    }
                }
                let (code, text) = if self.op == FinanceOp::Loan {
                    ("borrowings_received", "Отримання кредиту (позики)")
                } else {
                    ("loans_given", "Видача позики")
                };
                out.legs.push(self.leg(
                    &account,
                    amount,
                    code,
                    format!("{text} за договором {}", c.title()),
                )?);
                out.movements.push(debt_movement(
                    c,
                    DebtPart::Principal,
                    1,
                    Carried::new(amount, self.uah(amount)?),
                ));
                out.principal = amount;
            }
            // With the default `finance.feeRecognition = AMORTIZED` the fee is part of the first
            // measurement of the liability (НП(С)БО 13 п. 29): Дт 50/60 Кт 311. The closing step
            // `finance.interest` amortises it at the effective rate (п. 31). The contract's
            // principal does not change (`curAmount` 0): the register keeps the carrying amount in
            // hryvnias. A currency loan is not amortised, because its hryvnias are revalued from
            // the currency amount (П(С)БО 21), so its fee is expensed immediately.
            (FinanceOp::LoanFee, _)
                if !c.is_foreign()
                    && FeeRecognition::of(&self.ctx.policy(&c.org, self.date())?)?
                        == FeeRecognition::Amortized =>
            {
                out.legs.push(self.leg(
                    &account,
                    amount,
                    // інші платежі фінансової діяльності (3390) (unverified)
                    "other_financing_out",
                    format!(
                        "Комісія за кредитним договором {} — у первісну оцінку зобов'язання",
                        c.title()
                    ),
                )?);
                // The nominal owed does not change, the hryvnias carried go down by the fee.
                out.movements.push(debt_movement(
                    c,
                    DebtPart::Principal,
                    -1,
                    Carried::new(c.cur(Amount::ZERO), amount.amount()),
                ));
            }
            // `finance.feeRecognition = IMMEDIATE`: the fee is expensed immediately.
            (FinanceOp::LoanFee, _) => {
                let item = self
                    .ctx
                    .catalog_by_code(ExpenseItem::CODE, LOAN_FEES_ITEM)?
                    .map(|i| i.id);
                let fees = acc::OTHER_FINANCIAL_EXPENSES.code();
                out.legs.push(SettlementLeg {
                    account: fees.into(),
                    subs: engine::analytics::resolve::slots_of(
                        &self.chart,
                        fees,
                        &[(ExpenseItem::CODE, item)],
                    )
                    .map(Option::unwrap_or_default)
                    .to_vec(),
                    money: Valued::at(amount, &self.req.rate)?,
                    // інші платежі фінансової діяльності (3390) (unverified)
                    cash_flow: "other_financing_out",
                    content: format!("Комісія за кредитним договором {}", c.title()),
                });
            }
            (FinanceOp::LeasePayment, FinKind::LeaseInOperating) => {
                out.legs.push(self.leg(
                    &account,
                    amount,
                    "supplier_payments",
                    format!("Орендна плата за договором {}", c.title()),
                )?);
            }
            (FinanceOp::LeaseReceipt, FinKind::LeaseOutOperating) => {
                out.legs.push(self.leg(
                    &account,
                    amount,
                    "operating_lease_receipts",
                    format!("Орендна плата від орендаря за договором {}", c.title()),
                )?);
            }
            (FinanceOp::DepositPlacement | FinanceOp::DepositReturn, _) => {
                if c.deposit_account().is_some() {
                    return Err(Error::field(
                        "operation",
                        "Депозит до 3 місяців — еквівалент грошових коштів: розмістіть його переказом на депозитний рахунок (операція «Переказ на власний рахунок»)",
                    ));
                }
                if self.op == FinanceOp::DepositPlacement {
                    out.legs.push(self.leg(
                        &account,
                        amount,
                        "fin_investments_purchase",
                        format!("Розміщення депозиту за договором {}", c.title()),
                    )?);
                    out.movements.push(debt_movement(
                        c,
                        DebtPart::Principal,
                        1,
                        Carried::new(amount, self.uah(amount)?),
                    ));
                } else {
                    let placed = debt(self.ctx, c, DebtPart::Principal, self.at)?;
                    if amount.checked_cmp(placed.owed())? == Ordering::Greater {
                        return Err(Error::field(
                            AMOUNT,
                            format!(
                                "Сума {} перевищує суму депозиту за договором {}",
                                format::amount(amount.amount()),
                                format::amount(placed.owed().amount())
                            ),
                        ));
                    }
                    let book = placed.book_of(amount)?;
                    out.legs.push(SettlementLeg {
                        account: account.clone(),
                        subs: c.subs(&self.chart, &account),
                        money: Valued::new(amount, book).ok_or_else(|| {
                            Error::internal(format!(
                                "депозит у гривні за договором {}: гривні {} не дорівнюють сумі {}",
                                c.title(),
                                book,
                                amount.amount()
                            ))
                        })?,
                        cash_flow: "fin_investments_sale",
                        content: format!("Повернення депозиту за договором {}", c.title()),
                    });
                    out.movements.push(debt_movement(
                        c,
                        DebtPart::Principal,
                        -1,
                        Carried::new(amount, book),
                    ));
                }
                out.principal = amount;
            }
            // The repayments with interest: the loan, a finance lease, a loan issued, the interest
            // of a deposit or a loan issued.
            (
                FinanceOp::LoanRepayment
                | FinanceOp::LoanCollection
                | FinanceOp::InterestReceived
                | FinanceOp::LeasePayment
                | FinanceOp::LeaseReceipt,
                _,
            ) => self.repayment(&mut out)?,
        }
        Ok(out)
    }

    /// Repayments with interest: `loan_repayment`, `lease_payment` of a finance lease,
    /// `loan_collection`, `interest_received`.
    fn repayment(&self, out: &mut Settlement) -> Result<()> {
        let c = self.c;
        let ctx = self.ctx;
        let date = self.date();
        let amount = self.req.amount;
        let zero = c.cur(Amount::ZERO);
        let tl = Timeline::load(ctx, c, self.at)?;
        // 1. interest up to the payment date
        let through = accrual::accrue_through(c, date);
        let pending = accrual::pending(ctx, c, &tl, through, self.at)?;
        let accrued = accrual::post_accruals(
            ctx,
            c,
            &pending,
            self.req.rate,
            &mut out.entries,
            &mut out.movements,
        )?;
        let due = debt(ctx, c, DebtPart::Interest, self.at)?
            .checked_add(Carried::new(accrued.cur(), accrued.uah()))?;
        let due_cur = due.owed().max_of(zero)?;
        let interest_only = self.op == FinanceOp::InterestReceived;
        if interest_only && amount.checked_cmp(due.owed())? == Ordering::Greater {
            return Err(Error::field(
                AMOUNT,
                format!(
                    "Сума відсотків {} більша за нараховані на {} {}",
                    format::amount(amount.amount()),
                    date_ua(date),
                    format::amount(due_cur.amount())
                ),
            ));
        }
        let interest = amount.min_of(due_cur)?;
        let principal = amount.checked_sub(interest)?;
        // 2. the principal outstanding by account: 605/606 → 611/612 → the contract account
        let not_due = debt(ctx, c, DebtPart::Principal, self.at)?;
        let overdue = debt(ctx, c, DebtPart::Overdue, self.at)?;
        let outstanding = not_due.owed().checked_add(overdue.owed())?;
        if principal.checked_cmp(outstanding)? == Ordering::Greater {
            return Err(Error::field(
                AMOUNT,
                format!(
                    "Сума {} перевищує заборгованість за договором {} (тіло {}, відсотки {})",
                    format::amount(amount.amount()),
                    format::amount(outstanding.checked_add(due_cur)?.amount()),
                    format::amount(outstanding.amount()),
                    format::amount(due_cur.amount())
                ),
            ));
        }
        let mut parts = Parts {
            interest,
            interest_book: due.book_of(interest)?,
            principal: Vec::new(),
        };
        let mut left = principal;
        let foreign = c.is_foreign();
        // Overdue principal of a bank loan is on 605/606.
        if left.is_positive() && overdue.owed().is_positive() {
            let take = left.min_of(overdue.owed())?;
            let acc = if foreign {
                acc::OVERDUE_LOANS_FOREIGN.code()
            } else {
                acc::OVERDUE_LOANS_UAH.code()
            };
            parts
                .principal
                .push((acc.into(), take, self.book(overdue, take)?));
            left = left.checked_sub(take)?;
        }
        let account = c.account();
        let long = is_long_term_account(&account);
        let current = if foreign {
            acc::CURRENT_PORTION_OF_LONG_TERM_DEBT_FOREIGN.code()
        } else {
            acc::CURRENT_PORTION_OF_LONG_TERM_DEBT_UAH.code()
        };
        if left.is_positive() && long && c.kind.is_liability() {
            // The credit balance of 611/612 as a positive one.
            let part = gl_net(ctx, c, current, self.req.bound)?.negated();
            if part.owed().is_positive() {
                let take = left.min_of(part.owed())?;
                parts
                    .principal
                    .push((current.into(), take, part.book_of(take)?));
                left = left.checked_sub(take)?;
            }
        }
        if left.is_positive() {
            // What is left on the contract account: the principal less the current part.
            let on_account = if long && c.kind.is_liability() {
                not_due.checked_add(gl_net(ctx, c, current, self.req.bound)?)?
            } else {
                not_due
            };
            let take = left;
            parts
                .principal
                .push((account.clone(), take, self.book(on_account, take)?));
        }
        out.interest = interest;
        out.principal = principal;
        self.write(out, &parts)
    }

    fn write(&self, out: &mut Settlement, parts: &Parts) -> Result<()> {
        let c = self.c;
        let liability = c.kind.is_liability();
        let lease = c.kind == FinKind::LeaseInFinance;
        if parts.interest.is_positive() {
            let acc = if liability {
                accrual_accounts(c).1
            } else {
                acc::ACCRUED_INCOME.code()
            };
            let (code, text) = if liability {
                ("interest_paid", "Сплата відсотків")
            } else {
                ("interest_received", "Отримання відсотків")
            };
            let leg = self.leg(
                acc,
                parts.interest,
                code,
                format!("{text} за договором {}", c.title()),
            )?;
            out.movements.push(debt_movement(
                c,
                DebtPart::Interest,
                -1,
                Carried::new(parts.interest, parts.interest_book),
            ));
            out.legs.push(leg);
        }
        for (acc, cur, book) in &parts.principal {
            let (code, text) = match (liability, lease) {
                (true, true) => (
                    "finance_lease_paid",
                    "Погашення зобов'язання з фінансової оренди",
                ),
                (true, false) => ("borrowings_repaid", "Погашення тіла кредиту (позики)"),
                (false, _) => ("loans_repaid_to_us", "Повернення тіла позики"),
            };
            let leg = self.leg(
                acc,
                *cur,
                code,
                format!("{text} за договором {}", c.title()),
            )?;
            let part = if acc == acc::OVERDUE_LOANS_UAH.code()
                || acc == acc::OVERDUE_LOANS_FOREIGN.code()
            {
                DebtPart::Overdue
            } else {
                DebtPart::Principal
            };
            out.movements
                .push(debt_movement(c, part, -1, Carried::new(*cur, *book)));
            out.legs.push(leg);
        }
        Ok(())
    }
}
