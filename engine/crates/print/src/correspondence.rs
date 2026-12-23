//! The account correspondence that a form prints, taken only from the document's entries. This is
//! the only place in the print code that writes «Дт …» / «Кт …».
//!
//! A primary document shows the content of the operation (Закон № 996-XIV ст. 9 ч. 2): the accounts
//! it names are those its entries debit and credit, with their names from the chart of accounts
//! (Інструкція № 291). A form never writes an account of a correspondence from a literal or a
//! constant in the code: a transfer of materials debits 201, not the goods account 281; a
//! requisition under «Класи 8 і 9» debits 801; the cash receipt of a Z-report credits 703 and 702
//! as the entries do. The `print-literals` lint keeps «Дт {» / «Кт {» and an
//! `accounts: &'static str` field out of every other file of the print code.
//!
//! [`Correspondence`] is built from [`PrintEntry`] values, from [`PrintCtx::document_entries`] (the
//! stored entries of a posted document, or the entries that `post` would make for a draft) or
//! [`PrintCtx::entries`], and groups them by account pair in entry order. A form takes all of them
//! or the pairs of one role (a source, an account) and prints them in one of the presentations
//! below. A field of form data that holds a correspondence has this type, not `String`; it
//! serializes as [`Correspondence::text`].

use std::cell::RefCell;

use engine::{PrintCtx, PrintEntry, Result};
use kernel::{Amount, Id};
use serde::{Serialize, Serializer};

use crate::format;

/// One side of a pair: the account code and its name in the chart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountName {
    code: String,
    name: String,
}

impl AccountName {
    /// The account code («201»).
    pub fn code(&self) -> &str {
        &self.code
    }

    /// The account name in the chart of accounts («Сировина й матеріали»).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// «201 «Сировина й матеріали»» (the code only for an account the chart does not name).
    pub fn text(&self) -> String {
        if self.name.is_empty() {
            self.code.clone()
        } else {
            format!("{} «{}»", self.code, self.name)
        }
    }
}

/// An account a field of the document names, with its name in the chart (the expense account of
/// a requisition the closing writes 801 off to): «23 «Виробництво»».
pub fn account(ctx: &PrintCtx<'_>, code: &str) -> Result<AccountName> {
    let chart = ctx.chart()?;
    Ok(AccountName {
        code: code.to_string(),
        // saturate: an account the chart does not have prints by its code
        name: chart.get(code).map(|a| a.name.clone()).unwrap_or_default(),
    })
}

/// A pair of accounts with the total of its entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pair {
    dr: AccountName,
    cr: AccountName,
    amount: Amount,
}

impl Pair {
    pub fn dr(&self) -> &AccountName {
        &self.dr
    }

    pub fn cr(&self) -> &AccountName {
        &self.cr
    }

    /// The total of the pair's entries.
    pub fn amount(&self) -> Amount {
        self.amount
    }

    /// Whether the pair debits `dr` and credits `cr` (the codes of the chart).
    pub fn is(&self, dr: &str, cr: &str) -> bool {
        self.dr.code == dr && self.cr.code == cr
    }

    /// «Дт 282 Кт 285».
    pub fn codes(&self) -> String {
        format!("Дт {} Кт {}", self.dr.code, self.cr.code)
    }

    /// «Дт 201 «Сировина й матеріали» — Кт 201 «Сировина й матеріали»».
    pub fn names(&self) -> String {
        format!("Дт {} — Кт {}", self.dr.text(), self.cr.text())
    }
}

/// The amount that a counter account brings into (positive) or takes out of (negative) an account
/// according to the entries ([`Correspondence::against`]): a «Кореспондуючий рахунок, субрахунок»
/// row of a cash order (КО-1, КО-2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leg {
    pub account: AccountName,
    pub amount: Amount,
}

/// The pairs of accounts of a set of entries, grouped by debit and credit in the order of the
/// entries. Built only from entries ([`Correspondence::of`], [`Correspondence::document`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Correspondence {
    pairs: Vec<Pair>,
}

impl Correspondence {
    /// The pairs of `entries`.
    pub fn of(entries: &[PrintEntry]) -> Self {
        Self::of_selected(entries, |_| true)
    }

    /// The pairs of the entries `select` keeps (the entries of a role: a source, an account).
    pub fn of_selected(entries: &[PrintEntry], select: impl Fn(&PrintEntry) -> bool) -> Self {
        let mut pairs: Vec<Pair> = Vec::new();
        for e in entries.iter().filter(|e| select(e)) {
            match pairs
                .iter_mut()
                .find(|p| p.dr.code == e.dr && p.cr.code == e.cr)
            {
                Some(p) => p.amount += e.amount,
                None => pairs.push(Pair {
                    dr: AccountName {
                        code: e.dr.clone(),
                        name: e.dr_name.clone(),
                    },
                    cr: AccountName {
                        code: e.cr.clone(),
                        name: e.cr_name.clone(),
                    },
                    amount: e.amount,
                }),
            }
        }
        Correspondence { pairs }
    }

    /// The account pairs of a document's entries ([`PrintCtx::document_entries`]): the stored
    /// entries of a posted document, or the entries posting would make for a draft. Recorded for
    /// the print sample test ([`start`]).
    pub fn document(ctx: &PrintCtx<'_>, doc: &engine::Document) -> Result<Self> {
        let entries = ctx.document_entries(doc)?;
        record(doc.id, &entries);
        Ok(Self::of(&entries))
    }

    /// The pairs of a document's entries that `select` keeps; see [`Correspondence::document`].
    pub fn document_selected(
        ctx: &PrintCtx<'_>,
        doc: &engine::Document,
        select: impl Fn(&PrintEntry) -> bool,
    ) -> Result<Self> {
        let entries = ctx.document_entries(doc)?;
        record(doc.id, &entries);
        Ok(Self::of_selected(&entries, select))
    }

    /// The pairs of `self` that `select` keeps.
    pub fn select(&self, select: impl Fn(&Pair) -> bool) -> Self {
        Correspondence {
            pairs: self.pairs.iter().filter(|p| select(p)).cloned().collect(),
        }
    }

    pub fn pairs(&self) -> &[Pair] {
        &self.pairs
    }

    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    /// The total of the entries.
    pub fn total(&self) -> Amount {
        self.pairs.iter().map(|p| p.amount).sum()
    }

    /// The full text form: «Дт 201 «Сировина й матеріали» — Кт 201 «Сировина й матеріали» —
    /// 1 625,00 грн» for each pair, joined by «; ». A pair whose entries have no amount yet (a
    /// draft before costing) is printed without one.
    pub fn text(&self) -> String {
        self.pairs
            .iter()
            .map(|p| {
                if p.amount.is_zero() {
                    p.names()
                } else {
                    format!("{} — {} грн", p.names(), format::amount(p.amount))
                }
            })
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// The codes only: «Дт 282 Кт 285», pairs joined by «, ».
    pub fn codes(&self) -> String {
        self.pairs
            .iter()
            .map(Pair::codes)
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// «Дооцінка (Дт 282 Кт 285)»: a line of «Відображення в обліку» named by its operation, or the
    /// label alone if the document has no entries of this role.
    pub fn labelled(&self, label: &str) -> String {
        if self.pairs.is_empty() {
            label.to_string()
        } else {
            format!("{label} ({})", self.codes())
        }
    }

    /// One row per pair for a «Кореспонденція рахунків» list: the pair with its account names, and
    /// its amount («Дт 946 «Втрати від знецінення запасів» — Кт 281 «Товари на складі»»,
    /// «1 200,00»).
    pub fn rows(&self) -> Vec<(String, String)> {
        self.pairs
            .iter()
            .map(|p| (p.names(), format::amount(p.amount)))
            .collect()
    }

    /// One line per pair: «Дт 441 Кт 641 — 1 000,00».
    pub fn lines(&self) -> Vec<String> {
        self.pairs
            .iter()
            .map(|p| format!("{} — {}", p.codes(), format::amount(p.amount)))
            .collect()
    }

    /// The debit accounts of the pairs, each once, in the order of the entries.
    pub fn debits(&self) -> Vec<AccountName> {
        let mut out: Vec<AccountName> = Vec::new();
        for p in &self.pairs {
            if !out.iter().any(|a| a.code == p.dr.code) {
                out.push(p.dr.clone());
            }
        }
        out
    }

    /// The counter accounts of `account`, each with the amount it brings in (debit of `account`,
    /// positive) or takes out (credit, negative), in entry order. Counter accounts whose amounts
    /// cancel out are omitted. A Z-report's cash order prints them against the cash account (КО-1:
    /// «703 2 809,50», «702 305,50»).
    pub fn against(&self, account: &str) -> Vec<Leg> {
        let mut legs: Vec<Leg> = Vec::new();
        for p in &self.pairs {
            let (counter, amount) = if p.dr.code == account && p.cr.code != account {
                (&p.cr, p.amount)
            } else if p.cr.code == account && p.dr.code != account {
                (&p.dr, -p.amount)
            } else {
                continue;
            };
            match legs.iter_mut().find(|l| l.account.code == counter.code) {
                Some(l) => l.amount += amount,
                None => legs.push(Leg {
                    account: counter.clone(),
                    amount,
                }),
            }
        }
        legs.retain(|l| !l.amount.is_zero());
        legs
    }
}

impl Serialize for Correspondence {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.text())
    }
}

/// The entries a form read for a correspondence, by document: what the test of the print samples
/// compares with the entries of the document (`doc.movements`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read {
    pub doc: Id,
    /// `(debit, credit, amount)` of every entry read.
    pub entries: Vec<(String, String, Amount)>,
}

thread_local! {
    static RECORDING: RefCell<Option<Vec<Read>>> = const { RefCell::new(None) };
}

/// Starts recording the entries the forms of this thread read for a correspondence (the test of
/// the print samples, `every_print_form_prints_on_the_demo_year`).
pub fn start() {
    RECORDING.with(|r| *r.borrow_mut() = Some(Vec::new()));
}

/// Stops the recording of [`start`] and returns what was read.
pub fn finish() -> Vec<Read> {
    RECORDING.with(|r| {
        r.borrow_mut()
            .take()
            // saturate: no recording was started, so nothing was read
            .unwrap_or_default()
    })
}

fn record(doc: Id, entries: &[PrintEntry]) {
    RECORDING.with(|r| {
        if let Some(reads) = r.borrow_mut().as_mut() {
            reads.push(Read {
                doc,
                entries: entries
                    .iter()
                    .map(|e| (e.dr.clone(), e.cr.clone(), e.amount))
                    .collect(),
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(dr: &str, cr: &str, amount: &str, source: &str) -> PrintEntry {
        PrintEntry {
            line_no: 0,
            dr: dr.into(),
            dr_name: format!("рахунок {dr}"),
            dr_subs: vec![],
            cr: cr.into(),
            cr_name: format!("рахунок {cr}"),
            cr_subs: vec![],
            amount: amount.parse().unwrap(),
            qty: None,
            cur_amount: None,
            currency: None,
            content: String::new(),
            note: String::new(),
            writer: source.into(),
        }
    }

    #[test]
    fn pairs_are_grouped_in_the_order_of_the_entries() {
        let c = Correspondence::of(&[
            entry("201", "201", "1200", "inventory.costing"),
            entry("301", "703", "2809.50", "primary"),
            entry("201", "201", "425", "inventory.costing"),
        ]);
        assert_eq!(
            c.text(),
            "Дт 201 «рахунок 201» — Кт 201 «рахунок 201» — 1 625,00 грн; \
             Дт 301 «рахунок 301» — Кт 703 «рахунок 703» — 2 809,50 грн"
        );
        assert_eq!(c.codes(), "Дт 201 Кт 201, Дт 301 Кт 703");
        assert_eq!(c.total(), "4434.50".parse().unwrap());
        assert_eq!(
            serde_json::to_value(&c).unwrap(),
            serde_json::json!(c.text())
        );
    }

    #[test]
    fn a_selection_keeps_the_entries_of_a_role() {
        let entries = [
            entry("282", "285", "100", "primary"),
            entry("285", "282", "40", "primary"),
            entry("946", "282", "10", "retail.costing"),
        ];
        let up = Correspondence::of_selected(&entries, |e| e.cr == "285");
        assert_eq!(up.labelled("Дооцінка"), "Дооцінка (Дт 282 Кт 285)");
        let none = Correspondence::of_selected(&entries, |e| e.writer == "none");
        assert_eq!(none.labelled("Уцінка"), "Уцінка");
        assert_eq!(none.text(), "");
        assert_eq!(
            Correspondence::of(&entries).lines(),
            [
                "Дт 282 Кт 285 — 100,00",
                "Дт 285 Кт 282 — 40,00",
                "Дт 946 Кт 282 — 10,00"
            ]
        );
    }

    #[test]
    fn a_pair_without_an_amount_prints_the_accounts_only() {
        let c = Correspondence::of(&[entry("201", "201", "0", "primary")]);
        assert_eq!(c.text(), "Дт 201 «рахунок 201» — Кт 201 «рахунок 201»");
    }

    #[test]
    fn legs_against_the_cash_account() {
        let c = Correspondence::of(&[
            entry("301", "703", "2809.50", "primary"),
            entry("333", "703", "4915.50", "primary"),
            entry("301", "702", "305.50", "primary"),
            entry("704", "301", "150", "primary"),
            entry("301", "702", "-305.50", "primary"),
        ]);
        let legs = c.against("301");
        let shown: Vec<(&str, String)> = legs
            .iter()
            .map(|l| (l.account.code(), format::amount(l.amount)))
            .collect();
        assert_eq!(
            shown,
            [
                ("703", "2 809,50".to_string()),
                ("704", "-150,00".to_string())
            ]
        );
        assert_eq!(
            c.debits().iter().map(AccountName::text).collect::<Vec<_>>(),
            [
                "301 «рахунок 301»",
                "333 «рахунок 333»",
                "704 «рахунок 704»"
            ]
        );
    }
}
