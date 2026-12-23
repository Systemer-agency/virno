//! Typed accounts of the chart ([`ChartAccount`]). A constant of [`super::acc`] carries the account
//! code and, in its type, the kinds of its analytics ([`super::subconto`]). From a constant you can
//! build an entry side ([`Side`], [`entry`]), check whether it covers an account
//! ([`ChartAccount::covers`]) and read the typed analytics of an entry on it
//! ([`ChartAccount::dr_analytics`]).
//!
//! ```
//! use engine::acc;
//! use engine::typed::Ref;
//! use kernel::{Amount, Id};
//! let supplier: Ref<engine::kinds::Counterparty> = Ref::new(Id::new());
//! let bank: Ref<engine::kinds::BankAccount> = Ref::new(Id::new());
//! let e = acc::entry(
//!     acc::SUPPLIERS.with((supplier, None)),
//!     acc::BANK_UAH.with((bank, None)),
//!     Amount::from_int(1200),
//! );
//! assert_eq!((e.dr.as_str(), e.cr.as_str()), ("631", "311"));
//! assert_eq!(e.dr_sub[0], Some(supplier.id().to_string()));
//! ```
//!
//! An entry on 631 without its counterparty does not compile:
//!
//! ```compile_fail,E0308
//! use engine::acc;
//! use engine::typed::Ref;
//! let contract: Ref<engine::kinds::Contract> = Ref::new(kernel::Id::new());
//! let _ = acc::SUPPLIERS.with((None, Some(contract)));
//! ```

use std::fmt;
use std::marker::PhantomData;

use kernel::Amount;

use super::subconto::Analytics;
use crate::error::Result;
use crate::platform::ledger::accounts::Chart;
use crate::platform::ledger::gl::GlEntry;
use crate::platform::typed::Account;

/// An account of the chart described in code: its code and, in `K`, its subconto kinds in order
/// ([`Analytics`]: `()`, `(Counterparty, Option<Contract>)`, …). The constants are generated from
/// the chart description that seeds the database (`chart291.rs`), so a code that is not an account
/// of the chart does not compile. A sub-account that an organization creates is data: an
/// [`Account`] read from the database and checked at run time.
#[repr(transparent)]
pub struct ChartAccount<K> {
    code: &'static str,
    kinds: PhantomData<fn() -> K>,
}

impl<K> ChartAccount<K> {
    /// The constant of the account `code` (only the description of the chart makes them).
    pub(crate) const fn of(code: &'static str) -> Self {
        ChartAccount {
            code,
            kinds: PhantomData,
        }
    }

    /// The code of the account (`"631"`).
    pub const fn code(self) -> &'static str {
        self.code
    }

    /// The account as the value of a field ([`Account`]).
    pub fn account(self) -> Account {
        Account::stored(self.code)
    }

    /// Whether `code` is this account (the account itself, not a sub-account of it).
    pub fn is(self, code: &str) -> bool {
        self.code == code
    }

    /// Whether `account` is this account or one of its sub-accounts (`acc::CUSTOMERS` covers 36,
    /// 361 and an organization's 3611). The codes define the tree of the chart: a sub-account's
    /// code begins with its account's code. The chart of Наказ 291 is described this way
    /// ([`chart291`](super::chart291), where the parent is the longest prefix), and an account read
    /// from data goes through [`Account::parse`], which rejects one whose place in the tree does
    /// not match its code.
    pub fn covers(self, account: &Account) -> bool {
        account.code().starts_with(self.code)
    }

    /// The account as a member of a set of accounts (an [`AccountSet`](super::AccountSet)).
    pub const fn any(self) -> AnyAccount {
        AnyAccount(self.code)
    }
}

/// A chart account in code without the kinds of its analytics, used as a member of a set of
/// accounts ([`AccountSet`](super::AccountSet)). It is made only from a chart constant
/// ([`ChartAccount::any`]).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
#[repr(transparent)]
pub struct AnyAccount(&'static str);

impl AnyAccount {
    /// The account code.
    pub const fn code(self) -> &'static str {
        self.0
    }

    /// The account as the value of a field.
    pub fn account(self) -> Account {
        Account::stored(self.0)
    }

    /// Whether `account` is this account or one of its sub-accounts ([`ChartAccount::covers`]).
    pub fn covers(self, account: &Account) -> bool {
        account.code().starts_with(self.0)
    }
}

impl fmt::Display for AnyAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl<K: Analytics> ChartAccount<K> {
    /// The account's subconto kinds, in order.
    pub const KINDS: &'static [&'static str] = K::KINDS;

    /// The account's subconto kinds, in order, as the chart stores them.
    pub fn kinds(self) -> Vec<String> {
        K::KINDS.iter().map(|k| (*k).to_string()).collect()
    }

    /// An entry side on the account with the values of its analytics: the value for a single
    /// position, or a tuple of values in chart order (`(counterparty, contract)`). A required
    /// position takes `Ref<K>`, an optional one `Option<Ref<K>>`.
    pub fn with(self, args: K::Args) -> Side {
        Side {
            account: self.account(),
            subs: K::texts(&args),
        }
    }

    /// The debit analytics of `entry` when the debit is on this account or one of its sub-accounts
    /// ([`ChartAccount::covers`]). The values come in chart order, typed as [`ChartAccount::with`]
    /// takes them (`(Ref<Counterparty>, Option<Ref<Contract>>)` on 631), not as the stored texts by
    /// position, which refer to another catalog on another account. Returns `Ok(None)` when the
    /// debit is another account or a required position is empty, and an error when a stored value
    /// is not an id (damaged books, not a missing value).
    pub fn dr_analytics(self, entry: &GlEntry) -> Result<Option<K::Args>> {
        if !self.covers(&entry.dr) {
            return Ok(None);
        }
        K::read(&entry.dr_sub)
    }

    /// The credit analytics of `entry` ([`ChartAccount::dr_analytics`]).
    pub fn cr_analytics(self, entry: &GlEntry) -> Result<Option<K::Args>> {
        if !self.covers(&entry.cr) {
            return Ok(None);
        }
        K::read(&entry.cr_sub)
    }
}

impl ChartAccount<()> {
    /// An entry side on an account without analytics.
    pub fn side(self) -> Side {
        Side {
            account: self.account(),
            subs: Default::default(),
        }
    }
}

impl<K> Clone for ChartAccount<K> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<K> Copy for ChartAccount<K> {}
impl<K> PartialEq for ChartAccount<K> {
    fn eq(&self, other: &Self) -> bool {
        self.code == other.code
    }
}
impl<K> Eq for ChartAccount<K> {}
impl<K> fmt::Debug for ChartAccount<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ChartAccount({})", self.code)
    }
}
impl<K> fmt::Display for ChartAccount<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code)
    }
}
impl<K> From<ChartAccount<K>> for Account {
    fn from(a: ChartAccount<K>) -> Self {
        a.account()
    }
}

/// One side of an entry: a chart account with the stored values of its analytics, either typed by
/// the constant ([`ChartAccount::with`], [`ChartAccount::side`]) or placed by kind on an account
/// read from data ([`Side::by_kind`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Side {
    account: Account,
    subs: [Option<String>; 3],
}

impl Side {
    /// The side of a tax on the account of its card, the tax as its analytics (the only
    /// analytics of 64x / 65x): built by `core_catalogs::TaxSettlement::side` only.
    pub(crate) fn tax(account: Account, tax: kernel::Id) -> Side {
        Side {
            account,
            subs: [Some(tax.to_string()), None, None],
        }
    }

    /// A side on an account known only at run time (the account of an item, an option of the
    /// accounting policy, a sub-account of the organization). The values are given by subconto kind
    /// (`("item", item)`), and each goes to the position of its kind on the account in the chart;
    /// kinds the account does not have are left out ([`crate::analytics::resolve::slots_of`]). The
    /// account is an [`Account`]: of the chart, parsed or a constant.
    pub fn by_kind<S: crate::analytics::resolve::SlotText>(
        chart: &Chart,
        account: &Account,
        values: &[(&str, S)],
    ) -> Side {
        Side {
            account: account.clone(),
            subs: crate::analytics::resolve::slots_of(chart, account, values),
        }
    }

    /// The account of the side.
    pub fn account(&self) -> &Account {
        &self.account
    }
    /// The account code.
    pub fn code(&self) -> &str {
        self.account.code()
    }
    /// The stored subconto (ids), by position.
    pub fn subs(&self) -> &[Option<String>; 3] {
        &self.subs
    }
}

/// The entry Дт `dr` Кт `cr` of `amount`: the accounts and the subconto of the two sides.
pub fn entry(dr: Side, cr: Side, amount: Amount) -> GlEntry {
    GlEntry::between(dr.account, cr.account, amount).with_subs(dr.subs, cr.subs)
}
