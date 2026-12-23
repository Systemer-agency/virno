//! The turnovers of a period that are movements: «вступні проводки й дані до початку обліку не є
//! рухом».
//!
//! The opening balances are entered against the auxiliary account 00 (Інструкція № 291: «00
//! Допоміжний рахунок (введення залишків)» of the program, `acc::OPENING_BALANCES`): Дт 311 Кт 00
//! is money the enterprise had on the opening day, not a receipt of the year. A form that reads the
//! turnovers of a period (forms № 2 and № 3, the purchases and payments of Дія Сіті, the base of
//! the tax on withdrawn capital, the book of income) counts only the movements; the state on the
//! opening day is the state at the beginning of the period. The data «до початку обліку»
//! ([`super::pre_start`]) are not in the general ledger at all.
//!
//! The two are different types: there is no arithmetic between [`MovementTurnover`] and
//! [`OpeningEntry`], so a form that adds the opening balances to the turnovers of the year writes
//! that explicitly (`opening.amount()`), and the default read
//! ([`MovementReads::movement_turnovers`]) has no 00 in it.

use chrono::NaiveDate;
use kernel::{Amount, Id};

use crate::accounting::chart::acc;
use crate::error::Result;
use crate::gl::{CorrDetailRow, CorrQuery, EntryQuery, GlEntry, StoredGlEntry};
use crate::posting::PostingReads;
use crate::typed::Account;

/// Whether the entry is an opening balance: one of its sides is the auxiliary account 00 «введення
/// залишків». This is the only rule of «вступна проводка — не рух» for the readers that need the
/// opening entries themselves (the first year of the notes, the balance at the start of the cash
/// flow); the others read [`MovementReads`].
pub fn is_opening_entry(entry: &GlEntry) -> bool {
    opening_side(entry).is_some()
}

/// The side of the account an opening entry entered its balance on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpeningSide {
    /// Дт account Кт 00: a debit balance of the debit account.
    Debit,
    /// Дт 00 Кт account: a credit balance of the credit account.
    Credit,
}

/// The side of an opening entry ([`is_opening_entry`]); `None` if it is a movement.
pub fn opening_side(entry: &GlEntry) -> Option<OpeningSide> {
    let opening = acc::OPENING_BALANCES.code();
    if entry.cr.as_str() == opening {
        Some(OpeningSide::Debit)
    } else if entry.dr.as_str() == opening {
        Some(OpeningSide::Credit)
    } else {
        None
    }
}

/// A turnover of an account against a corresponding account in a period, which is a movement:
/// the corresponding account is not 00.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovementTurnover {
    account: String,
    corr: String,
    dr: Amount,
    cr: Amount,
}

impl MovementTurnover {
    /// The leaf account within the queried one.
    pub fn account(&self) -> &str {
        &self.account
    }

    /// The corresponding account (empty for a single-sided entry; never 00).
    pub fn corr(&self) -> &str {
        &self.corr
    }

    /// The debit turnover of [`Self::account`] against the credit of [`Self::corr`].
    pub fn dr(&self) -> Amount {
        self.dr
    }

    /// The credit turnover of [`Self::account`] against the debit of [`Self::corr`].
    pub fn cr(&self) -> Amount {
        self.cr
    }
}

/// A turnover by subconto ([`MovementReads::movement_turnovers_by_subconto`]) that is a movement:
/// the corresponding account is not 00.
#[derive(Debug, Clone, PartialEq)]
pub struct MovementDetail(CorrDetailRow);

impl MovementDetail {
    /// The leaf account within the queried one.
    pub fn account(&self) -> &str {
        &self.0.account
    }

    /// The account's own subconto (empty beyond `group_by_subconto`).
    pub fn sub(&self) -> &[Option<String>; 3] {
        &self.0.sub
    }

    /// The corresponding leaf account (empty for a single-sided entry; never 00).
    pub fn corr(&self) -> &str {
        &self.0.corr
    }

    /// The subconto of the corresponding side (empty beyond `group_by_corr_subconto`).
    pub fn corr_sub(&self) -> &[Option<String>; 3] {
        &self.0.corr_sub
    }

    /// The debit turnover of [`Self::account`] against the credit of [`Self::corr`].
    pub fn dr(&self) -> Amount {
        self.0.dr
    }

    /// The credit turnover of [`Self::account`] against the debit of [`Self::corr`].
    pub fn cr(&self) -> Amount {
        self.0.cr
    }
}

/// The opening balance of an account entered in a period (its correspondence with 00): the state
/// on the opening day, not a movement of the period.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpeningEntry {
    account: String,
    dr: Amount,
    cr: Amount,
}

impl OpeningEntry {
    /// The leaf account within the queried one.
    pub fn account(&self) -> &str {
        &self.account
    }

    /// The debit balance entered (Дт account Кт 00).
    pub fn dr(&self) -> Amount {
        self.dr
    }

    /// The credit balance entered (Дт 00 Кт account).
    pub fn cr(&self) -> Amount {
        self.cr
    }

    /// The net balance entered, debit positive.
    pub fn amount(&self) -> Amount {
        self.dr - self.cr
    }
}

/// The movement reads on every context that reads the books (`ctx.movement_turnovers(…)`).
pub trait MovementReads {
    /// The turnovers of `account` (with its sub-accounts) by corresponding accounts for
    /// `from..=to` that are movements: without the correspondence with 00.
    fn movement_turnovers(
        &self,
        org: &Id,
        account: &Account,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<MovementTurnover>>;

    /// The turnovers of `q` by subconto ([`PostingReads::corr_turnovers_by_subconto`]) that are
    /// movements: without the correspondence with 00.
    fn movement_turnovers_by_subconto(
        &self,
        org: &Id,
        q: &CorrQuery,
    ) -> Result<Vec<MovementDetail>>;

    /// The entries of `q` ([`PostingReads::gl_entries`]) that are movements: without the opening
    /// entries ([`is_opening_entry`]).
    fn movement_entries(&self, q: &EntryQuery) -> Result<Vec<StoredGlEntry>>;

    /// The opening balances of `account` (with its sub-accounts) entered in `from..=to`: its
    /// correspondence with 00, one row per leaf account.
    fn opening_entries(
        &self,
        org: &Id,
        account: &Account,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<OpeningEntry>>;
}

impl<C: PostingReads + ?Sized> MovementReads for C {
    fn movement_turnovers(
        &self,
        org: &Id,
        account: &Account,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<MovementTurnover>> {
        Ok(split(self.corr_turnovers(org, account.code(), from, to)?).0)
    }

    fn movement_turnovers_by_subconto(
        &self,
        org: &Id,
        q: &CorrQuery,
    ) -> Result<Vec<MovementDetail>> {
        let opening = acc::OPENING_BALANCES.code();
        Ok(self
            .corr_turnovers_by_subconto(org, q)?
            .into_iter()
            .filter(|r| r.corr != opening)
            .map(MovementDetail)
            .collect())
    }

    fn movement_entries(&self, q: &EntryQuery) -> Result<Vec<StoredGlEntry>> {
        Ok(self
            .gl_entries(q)?
            .into_iter()
            .filter(|e| !is_opening_entry(&e.entry))
            .collect())
    }

    fn opening_entries(
        &self,
        org: &Id,
        account: &Account,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<OpeningEntry>> {
        Ok(split(self.corr_turnovers(org, account.code(), from, to)?).1)
    }
}

/// Splits the turnover rows by corresponding accounts into movements and opening balances.
fn split(rows: Vec<crate::gl::CorrRow>) -> (Vec<MovementTurnover>, Vec<OpeningEntry>) {
    let opening = acc::OPENING_BALANCES.code();
    let mut moves = Vec::new();
    let mut openings: Vec<OpeningEntry> = Vec::new();
    for r in rows {
        if r.corr == opening {
            match openings.iter_mut().find(|o| o.account == r.account) {
                Some(o) => {
                    o.dr += r.dr;
                    o.cr += r.cr;
                }
                None => openings.push(OpeningEntry {
                    account: r.account,
                    dr: r.dr,
                    cr: r.cr,
                }),
            }
        } else {
            moves.push(MovementTurnover {
                account: r.account,
                corr: r.corr,
                dr: r.dr,
                cr: r.cr,
            });
        }
    }
    (moves, openings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gl::CorrRow;

    fn row(account: &str, corr: &str, dr: i64, cr: i64) -> CorrRow {
        CorrRow {
            account: account.into(),
            corr: corr.into(),
            dr: Amount::from_scaled(dr),
            cr: Amount::from_scaled(cr),
        }
    }

    #[test]
    fn the_correspondence_with_00_is_not_a_movement() {
        let (moves, openings) = split(vec![
            row("311", "00", 5_000_000, 0),
            row("311", "361", 1_200_000, 0),
            row("311", "631", 0, 300_000),
        ]);
        assert_eq!(moves.len(), 2);
        assert!(moves.iter().all(|m| m.corr() != "00"));
        assert_eq!(openings.len(), 1);
        assert_eq!(openings[0].account(), "311");
        assert_eq!(openings[0].amount(), Amount::from_scaled(5_000_000));
    }
}
