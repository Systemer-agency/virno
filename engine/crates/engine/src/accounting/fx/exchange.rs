//! `engine.currency_exchange_net` — a purchase or a sale of currency books only its result: the
//! difference between the hryvnias of the bank and the book value of the currency, on 711 (a gain)
//! or 942 (a loss), never both, never a whole amount of the exchange.
//!
//! Law: НП(С)БО 15 «Дохід» п. 6.8 («Не визнаються доходами … Сума балансової вартості валюти»),
//! п. 4 (балансова вартість валюти — за курсом на дату операції); НП(С)БО 16 «Витрати» п. 9.6 («Не
//! визнаються витратами … Балансова вартість валюти»); Інструкція № 291, субрахунки 711 і 942 —
//! «додатна (від'ємна) різниця між ціною купівлі-продажу іноземної валюти та її балансовою
//! вартістю».
//!
//! The rule reads the entries of a document with the capability `CurrencyExchange`: the money
//! (30, 31) goes through the transit account 33 «Інші кошти»; what closes the transit with an account
//! that is not money is the result — a gain (Дт 33 Кт …) or a loss (Дт … Кт 33), but for what
//! happens to the money in transit when the bank debits and credits on different days: the exchange
//! difference of the currency on 334 (714 / 945, НП(С)БО 21 п. 8) and the commission withheld out
//! of it (92). Then
//! * the transit closes within the document (the hryvnias that entered it left it), unless the bank
//!   has not credited the second account yet — the money in transit is then an asset of the balance
//!   sheet (line 1165). The currency on 334 that passed a month end in transit closes in the
//!   currency: the hryvnias of its revaluation are of the closing (`fx_revaluation`);
//! * a gain and a loss are not both there;
//! * the credit of 711 is the gain (a sale posted gross credits 711 with the whole proceeds);
//! * the debit of 942 is not above the loss (a sale posted gross debits 942 with the book value).
//!
//! A violation is a defect of the program: the documents build their entries themselves.

use crate::acc;
use kernel::Amount;
use serde::Serialize;

use crate::accounting::caps::Cap;
use crate::accounting::format::money;
use crate::accounting::invariants::SINCE;
use crate::accounting::invariants::links::value;
use crate::error::Result;
use crate::platform::integrity::{
    Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RecorderData,
    RuleMeta,
};

/// Code of the rule.
pub const CURRENCY_EXCHANGE_NET: &str = "engine.currency_exchange_net";

/// The money accounts (Інструкція № 291: 30 «Готівка», 31 «Рахунки в банках»).
const MONEY: &[&str] = &[acc::CASH.code(), acc::BANK_ACCOUNTS.code()];
/// The transit of an exchange: 33 «Інші кошти» (333, 334).
const TRANSIT: &str = acc::OTHER_FUNDS.code();
/// «Дохід від купівлі-продажу іноземної валюти».
const GAIN: &str = acc::CURRENCY_TRADING_INCOME.code();
/// «Витрати на купівлю-продаж іноземної валюти».
const LOSS: &str = acc::CURRENCY_TRADING_EXPENSES.code();
/// The currency in transit.
const TRANSIT_FOREIGN: &str = acc::CASH_IN_TRANSIT_FOREIGN.code();
/// The exchange difference of money and the commission of the bank: not the result of an exchange.
const FX_GAIN: &str = acc::OPERATING_EXCHANGE_GAINS.code();
const FX_LOSS: &str = acc::OPERATING_EXCHANGE_LOSSES.code();
const COMMISSION: &str = acc::ADMINISTRATIVE_EXPENSES.code();

/// See the module documentation.
pub struct CurrencyExchangeNet;

/// The totals of the entries of an exchange ([`exchange_sums`]); the numbers of a finding.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExchangeSums {
    /// The transit closed by an account that is not money: Дт 33 Кт … .
    pub gain: Amount,
    /// Дт … Кт 33.
    pub loss: Amount,
    /// Debit minus credit of the transit within the document.
    pub transit_net: Amount,
    /// The credit of 711 (minus its debit).
    pub on_711: Amount,
    /// The debit of 942 (minus its credit).
    pub on_942: Amount,
    /// The bank credited the second account: Дт 30, 31 Кт 33.
    pub credited: bool,
}

/// Sums the entries `(debit, credit, amount)` of an exchange; `under(account, group)` tells whether
/// an account is under a group of the chart.
pub fn exchange_sums<'a>(
    entries: impl IntoIterator<Item = (&'a str, &'a str, Amount)>,
    under: impl Fn(&str, &str) -> bool,
) -> ExchangeSums {
    let money = |a: &str| MONEY.iter().any(|m| under(a, m));
    let transit = |a: &str| under(a, TRANSIT);
    let mut s = ExchangeSums::default();
    // The commission and the exchange loss of the document, and the part of them credited to the
    // money itself: the rest left the transit (directly or through class 8).
    let (mut other_expense, mut out_of_money) = (Amount::ZERO, Amount::ZERO);
    for (dr, cr, amount) in entries {
        if transit(cr) && money(dr) {
            s.credited = true;
        }
        if under(dr, COMMISSION) || under(dr, FX_LOSS) {
            other_expense += amount;
        }
        if money(cr) && !money(dr) && !transit(dr) {
            out_of_money += amount;
        }
        if transit(dr) {
            s.transit_net += amount;
            if !money(cr) && !transit(cr) && !under(cr, FX_GAIN) {
                s.gain += amount;
            }
        }
        if transit(cr) {
            s.transit_net -= amount;
            if !money(dr) && !transit(dr) {
                s.loss += amount;
            }
        }
        if under(cr, GAIN) {
            s.on_711 += amount;
        }
        if under(dr, GAIN) {
            s.on_711 -= amount;
        }
        if under(dr, LOSS) {
            s.on_942 += amount;
        }
        if under(cr, LOSS) {
            s.on_942 -= amount;
        }
    }
    s.loss -= (other_expense - out_of_money).max(Amount::ZERO);
    s
}

impl ExchangeSums {
    /// The messages about what is wrong (empty if the exchange books only its result).
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        // Hryvnias or currency the bank has not credited yet stay in transit.
        if self.credited && !self.transit_net.is_zero() {
            out.push(format!(
                "транзитний рахунок 33 не закрито на {}",
                money(self.transit_net)
            ));
        }
        let income = self.gain.max(self.on_711);
        let expense = self.loss.max(self.on_942);
        if income.is_positive() && expense.is_positive() {
            out.push(format!(
                "і дохід {}, і витрати {} — результат обміну один",
                money(income),
                money(expense)
            ));
        }
        if self.on_711 != self.gain {
            out.push(format!(
                "кредит 711 — {}, а додатна різниця — {}",
                money(self.on_711),
                money(self.gain)
            ));
        }
        if self.on_942 > self.loss {
            out.push(format!(
                "дебет 942 — {}, а від'ємна різниця — {}",
                money(self.on_942),
                money(self.loss)
            ));
        }
        out
    }
}

/// Whether the document moved currency on 334 in more than one month and all of it left: the
/// hryvnias left on the account are those of the revaluation of the month ends passed, which the
/// closing booked.
fn revalued_in_transit(doc: &RecorderData, under: impl Fn(&str, &str) -> bool) -> bool {
    let mut months = std::collections::BTreeSet::new();
    let mut currency = Amount::ZERO;
    for e in &doc.entries {
        for (account, cur, sign) in [
            (&e.entry.dr, e.entry.dr_cur, 1),
            (&e.entry.cr, e.entry.cr_cur, -1),
        ] {
            if under(account.as_str(), TRANSIT_FOREIGN) {
                months.insert(kernel::Period::of(e.moment.date));
                // saturate: an entry without a currency moves none of it
                let amount = cur.map(|c| c.amount()).unwrap_or(Amount::ZERO);
                currency += if sign > 0 { amount } else { -amount };
            }
        }
    }
    months.len() > 1 && currency.is_zero()
}

impl Invariant for CurrencyExchangeNet {
    fn code(&self) -> &str {
        CURRENCY_EXCHANGE_NET
    }

    fn label(&self) -> &str {
        "Купівля і продаж валюти: у доходах чи витратах лише різниця з балансовою вартістю"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 15 п. 6.8, НП(С)БО 16 п. 9.6 (балансова вартість валюти не є ні доходом, ні витратами); Інструкція № 291, субрахунки 711, 942"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "НП(С)БО 15 «Дохід»",
                "п. 4, 6.8",
                2020,
                11,
                3,
            ))
            .also(Basis::verified("НП(С)БО 16 «Витрати»", "п. 9.6", 2020, 11, 3))
            .also(Basis::verified(
                "Інструкція № 291",
                "субрахунки 711, 942",
                2026,
                11,
                20,
            ))
            .area("entry")
            .level(Level::L1)
            .gate(Gate::Commit)
            // The documents build the entries themselves: a defect of the program.
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerRecorder)
            .accounts(&[TRANSIT, GAIN, LOSS])
            // The operations it guards, «Купівля валюти» and «Продаж валюти», are declared by their
            // module (`DocDecl::legal_path`), because the core does not name the codes of modules.
            .violation_test(
                "engine/crates/engine/tests/it/integrity_core_rules.rs::a_currency_exchange_with_both_income_and_expense_is_rolled_back",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if !ctx
            .read
            .app()
            .document_has(&doc.doc_type, Cap::CurrencyExchange)
        {
            return Ok(());
        }
        let mut sums = exchange_sums(
            doc.entries
                .iter()
                .map(|e| (e.entry.dr.as_str(), e.entry.cr.as_str(), e.entry.amount)),
            |a, g| ctx.chart.is_under(a, g),
        );
        if revalued_in_transit(doc, |a, g| ctx.chart.is_under(a, g)) {
            sums.transit_net = Amount::ZERO;
        }
        let problems = sums.problems();
        if problems.is_empty() {
            return Ok(());
        }
        let magnitude = (sums.on_711 - sums.gain)
            .abs()
            .max((sums.on_942 - sums.loss).abs());
        out.push(
            Finding::new(format!(
                "Обмін валюти проведено не різницею: {}",
                problems.join("; ")
            ))
            .document(doc.id)
            .at(doc.date)
            .magnitude(magnitude.decimal())
            // One finding of the document: the key of the whole recorder.
            .details(value(&sums))
            .cause("Купівля чи продаж валюти показали в доходах або витратах не лише різницю між сумою банку і балансовою вартістю валюти")
            .fix("Повідомте про помилку програми: документ сам будує проводки (НП(С)БО 15 п. 6.8, НП(С)БО 16 п. 9.6)"),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn under(account: &str, group: &str) -> bool {
        account.starts_with(group)
    }

    fn sums(entries: &[(&str, &str, &str)]) -> ExchangeSums {
        exchange_sums(entries.iter().map(|(d, c, x)| (*d, *c, a(x))), under)
    }

    #[test]
    fn a_sale_by_difference_holds() {
        // 5 000 USD, НБУ 41,75, bank 41,80
        let s = sums(&[
            ("312", "714", "250"),
            ("334", "312", "208750"),
            ("311", "334", "209000"),
            ("334", "711", "250"),
            ("92", "311", "418"),
        ]);
        assert_eq!(s.gain, a("250"));
        assert!(s.problems().is_empty(), "{:?}", s.problems());
        // A loss through class 8 (the policy «класи 8 і 9»): Дт 84 Кт 334, Дт 942 Кт 84.
        let s = sums(&[
            ("334", "312", "208750"),
            ("311", "334", "208500"),
            ("84", "334", "250"),
            ("942", "84", "250"),
        ]);
        assert!(s.problems().is_empty(), "{:?}", s.problems());
    }

    #[test]
    fn a_sale_settled_on_a_later_day_holds() {
        // 10 000 USD: НБУ 41,00 → 41,10, bank 41,20, the commission 2 060,00 out of the proceeds
        let s = sums(&[
            ("334", "312", "410000"),
            ("334", "714", "1000"),
            ("311", "334", "409940"),
            ("92", "334", "2060"),
            ("334", "711", "1000"),
        ]);
        assert_eq!((s.gain, s.loss), (a("1000"), a("0")));
        assert!(s.problems().is_empty(), "{:?}", s.problems());
        // The same expenses through class 8, and a rate that fell: 41,00 → 40,90, bank 40,80.
        let s = sums(&[
            ("334", "312", "410000"),
            ("84", "334", "1000"),
            ("945", "84", "1000"),
            ("311", "334", "405940"),
            ("84", "334", "2060"),
            ("92", "84", "2060"),
            ("84", "334", "1000"),
            ("942", "84", "1000"),
        ]);
        assert_eq!((s.gain, s.loss), (a("0"), a("1000")));
        assert!(s.problems().is_empty(), "{:?}", s.problems());
    }

    #[test]
    fn money_in_transit_holds_until_credited() {
        let s = sums(&[("333", "311", "412050")]);
        assert_eq!(s.transit_net, a("412050"));
        assert!(s.problems().is_empty(), "{:?}", s.problems());
        // Credited, the hryvnias left on 333 are a defect.
        let s = sums(&[("333", "311", "412050"), ("312", "333", "411000")]);
        assert_eq!(s.problems().len(), 1, "{:?}", s.problems());
    }

    #[test]
    fn a_gross_sale_is_found() {
        let s = sums(&[
            ("334", "312", "208750"),
            ("311", "711", "209000"),
            ("942", "334", "208750"),
        ]);
        let p = s.problems();
        assert_eq!(p.len(), 2, "{p:?}");
        assert!(
            p[0].contains("і дохід 209 000,00 грн, і витрати 208 750,00 грн"),
            "{p:?}"
        );
        assert!(p[1].contains("кредит 711"), "{p:?}");
    }

    #[test]
    fn a_purchase_with_a_loss_on_949_holds() {
        let s = sums(&[
            ("333", "311", "209000"),
            ("312", "333", "208750"),
            ("949", "333", "250"),
        ]);
        assert!(s.problems().is_empty(), "{:?}", s.problems());
    }
}
