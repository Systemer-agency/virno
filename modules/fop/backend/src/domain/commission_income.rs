//! The income of a principal from the sales of a commission agent, beyond the money the agent
//! transfers: the fee the agent withheld from the proceeds and the part settled by an offset.
//! Pure: the events of one contract in time order come from `calculators::commission_income`.
//!
//! * Дохід — уся виручка від продажу комісіонером: утримана винагорода дохід не зменшує (ПКУ пп. 1
//!   п. 292.1; ЦКУ ст. 1020; ЗІР 107.01.03 № 43022 — допоміжне).
//! * Дата доходу утриманої винагороди — перше надходження коштів за звітом (п. 292.6 ПКУ) або, за
//!   обліковою політикою, дата звіту комісіонера; без надходження — дата взаємозаліку.
//! * Частина, погашена взаємозаліком, — дохід датою взаємозаліку за ставкою 15 % (п. 291.6, пп. 3
//!   п. 293.4 ПКУ).
//!
//! The rule follows the answer of an accounting expert.
//!
//! The debts of the contract are paid in the order they arise. A row depends only on the events
//! before it, so a recalculation from any moment gives the same rows as a full one.

use std::collections::VecDeque;

use engine::prelude::*;

use super::income_split::vat_part;

/// What changed the debt of the agent under the contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The report of the agent: its proceeds with their VAT and the fee withheld from them.
    Report {
        proceeds: Amount,
        vat: Amount,
        withheld: Amount,
        /// The fee is income on the report date, not of the money.
        fee_on_report: bool,
    },
    /// Another debt of the agent, or money returned to it.
    Debt(Amount),
    /// The debt is settled.
    Settled(Amount, By),
}

/// How a debt is settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    Money,
    Offset,
    /// Neither money nor an offset (the debt passed to another party): no income of its own, the
    /// withheld fee is still income.
    Other,
}

/// What a row of income is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The fee withheld by the agent.
    Fee,
    /// The proceeds settled by an offset.
    Offset,
}

/// Income of the event `event` from the report `report` (indexes of the events), VAT included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Income {
    pub event: usize,
    pub report: usize,
    pub part: Part,
    pub gross: Amount,
    pub vat: Amount,
}

/// A debt of the agent not yet settled.
struct Open {
    left: Amount,
    /// The report it comes from; `None`: another debt.
    report: Option<ReportSale>,
}

#[derive(Clone, Copy)]
struct ReportSale {
    event: usize,
    proceeds: Amount,
    vat: Amount,
    /// The withheld fee not yet in the income.
    fee: Amount,
}

impl ReportSale {
    fn income(&self, event: usize, part: Part, gross: Amount) -> Income {
        Income {
            event,
            report: self.event,
            part,
            gross,
            vat: vat_part(self.vat, gross, self.proceeds),
        }
    }

    /// The report is settled by `amount` at `event`: the withheld fee is income with the first
    /// settlement, the part settled by an offset — with its own.
    fn settle(&mut self, event: usize, amount: Amount, by: By, out: &mut Vec<Income>) {
        self.take_fee(event, out);
        match by {
            By::Offset => out.push(self.income(event, Part::Offset, amount)),
            By::Money | By::Other => {}
        }
    }

    fn take_fee(&mut self, event: usize, out: &mut Vec<Income>) {
        if self.fee.is_positive() {
            out.push(self.income(event, Part::Fee, self.fee));
            self.fee = Amount::ZERO;
        }
    }
}

/// The income of the events of one contract of commission.
pub fn commission_income(events: &[Event]) -> Vec<Income> {
    let mut out = Vec::new();
    let mut debts: VecDeque<Open> = VecDeque::new();
    // What was settled ahead of a debt.
    let mut ahead: VecDeque<(Amount, By)> = VecDeque::new();
    for (i, event) in events.iter().enumerate() {
        let mut debt = match *event {
            Event::Report {
                proceeds,
                vat,
                withheld,
                fee_on_report,
            } => {
                let mut sale = ReportSale {
                    event: i,
                    proceeds,
                    vat,
                    fee: withheld,
                };
                let left = proceeds - withheld;
                // Nothing is left to transfer: no money will follow (unverified: the answer names a
                // report with a rest).
                if fee_on_report || !left.is_positive() {
                    sale.take_fee(i, &mut out);
                }
                Open {
                    left,
                    report: Some(sale),
                }
            }
            Event::Debt(amount) => Open {
                left: amount,
                report: None,
            },
            Event::Settled(amount, by) => {
                let mut rest = amount;
                while rest.is_positive() {
                    let Some(front) = debts.front_mut() else {
                        ahead.push_back((rest, by));
                        break;
                    };
                    let part = front.left.min_of(rest);
                    if let Some(sale) = &mut front.report {
                        sale.settle(i, part, by, &mut out);
                    }
                    front.left -= part;
                    rest -= part;
                    if !front.left.is_positive() {
                        debts.pop_front();
                    }
                }
                continue;
            }
        };
        while debt.left.is_positive()
            && let Some((amount, by)) = ahead.front_mut()
        {
            let part = debt.left.min_of(*amount);
            if let Some(sale) = &mut debt.report {
                sale.settle(i, part, *by, &mut out);
            }
            debt.left -= part;
            *amount -= part;
            if !amount.is_positive() {
                ahead.pop_front();
            }
        }
        if debt.left.is_positive() {
            debts.push_back(debt);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn report(proceeds: &str, withheld: &str, fee_on_report: bool) -> Event {
        Event::Report {
            proceeds: a(proceeds),
            vat: Amount::ZERO,
            withheld: a(withheld),
            fee_on_report,
        }
    }

    fn rows(events: &[Event]) -> Vec<(usize, Part, Amount)> {
        commission_income(events)
            .into_iter()
            .map(|r| (r.event, r.part, r.gross))
            .collect()
    }

    /// 10 000,00 = винагорода 1 000,00 + 4 000,00 + 5 000,00: винагорода — з першим надходженням.
    #[test]
    fn the_fee_is_income_with_the_first_money_of_the_report() {
        let money = |s| Event::Settled(a(s), By::Money);
        assert_eq!(
            rows(&[report("10000", "1000", false), money("4000"), money("5000")]),
            [(1, Part::Fee, a("1000"))]
        );
        assert_eq!(
            rows(&[report("10000", "1000", true), money("4000"), money("5000")]),
            [(0, Part::Fee, a("1000"))]
        );
    }

    /// Без надходжень: решту 9 000,00 зараховано — обидві частини датою взаємозаліку.
    #[test]
    fn an_offset_is_income_together_with_the_fee() {
        assert_eq!(
            rows(&[
                report("10000", "1000", false),
                Event::Settled(a("9000"), By::Offset)
            ]),
            [(1, Part::Fee, a("1000")), (1, Part::Offset, a("9000"))]
        );
    }

    /// Гроші 9 000,00 закривають перший звіт; винагорода другого чекає свого надходження.
    #[test]
    fn the_money_pays_the_oldest_report() {
        let events = [
            report("10000", "1000", false),
            report("5000", "500", false),
            Event::Settled(a("9000"), By::Money),
            Event::Settled(a("4500"), By::Money),
        ];
        assert_eq!(
            rows(&events),
            [(2, Part::Fee, a("1000")), (3, Part::Fee, a("500"))]
        );
    }

    /// Аванс комісіонера 3 000,00 до звіту — перше надходження за ним; борг іншого документа
    /// винагороди не чіпає; звіт, утриманий повністю, — датою звіту.
    #[test]
    fn money_ahead_another_debt_and_nothing_to_transfer() {
        assert_eq!(
            rows(&[
                Event::Settled(a("3000"), By::Money),
                report("10000", "1000", false)
            ]),
            [(1, Part::Fee, a("1000"))]
        );
        assert_eq!(
            rows(&[
                Event::Debt(a("700")),
                report("10000", "1000", false),
                Event::Settled(a("700"), By::Offset)
            ]),
            []
        );
        assert_eq!(
            rows(&[report("800", "800", false)]),
            [(0, Part::Fee, a("800"))]
        );
    }

    /// Платник ПДВ: ПДВ у частинах — частка ПДВ виручки: 2 000 × 1 200 / 12 000 = 200.
    #[test]
    fn the_vat_is_the_share_of_the_proceeds() {
        let events = [
            Event::Report {
                proceeds: a("12000"),
                vat: a("2000"),
                withheld: a("1200"),
                fee_on_report: false,
            },
            Event::Settled(a("10800"), By::Money),
        ];
        assert_eq!(commission_income(&events)[0].vat, a("200"));
    }
}
