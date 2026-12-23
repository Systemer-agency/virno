//! The kinds of analytics (subconto) of chart accounts, in the account's type. A chart constant
//! ([`super::acc`]) carries its subconto kinds in order, each either required (the marker of its
//! catalog, `Counterparty`) or optional (`Option<Contract>`). The values of an entry side are then
//! a tuple of typed references of exactly those kinds ([`super::ChartAccount::with`]), so an entry
//! on 631 without a counterparty, or with an item where the counterparty goes, does not compile.
//!
//! **Required** follows the analytics that the law names for an account
//! (`engine.entry_required_subconto`, `crate::accounting::invariants::required_kinds`: a
//! counterparty on 36, 37, 63, 68, an employee on 372 and 66, an item and a warehouse on the stock
//! accounts, a cash desk on 30, a bank account on 31); the test
//! `chart::tests::the_required_analytics_of_the_types_is_the_rule` keeps the two the same. A kind
//! the rule does not require is optional, and the program fills it when it knows it.
//!
//! Sub-accounts that an organization creates as data inherit the analytics of their account and are
//! checked at run time. So are the kinds that modules add to a chart account (the point
//! `ChartPatches`: the contract on 283 and 206 of commission trade): a side built from a constant
//! leaves the added position empty, and the module fills it.

use crate::error::{Error, Result};
use crate::platform::typed::{Kind, Ref};

pub use crate::accounting::kinds::{
    BankAccount, CashDesk, CashFlowItem, Contract, Counterparty, Employee, ExpenseItem, Tax,
};
// «Необоротний актив»: the marker is next to its card (`accounting/assets/card.rs`), one marker per
// code (`App::build`).
pub use crate::accounting::assets::card::FixedAsset;
// «Об'єкт розподілу в часі»: the subconto of 39 and 69, next to its service.
pub use crate::accounting::deferrals::Deferral;

// The markers of core catalogs that are subconto kinds are next to their catalogs, one marker per
// code (`App::build`).
pub use crate::accounting::catalogs::{
    Division, EquityMovement, IncomeItem, Item, ReceivableItem, Term, Warehouse,
};
// «Вид залишку ПДВ»: the third analytics of 643, next to the rule of its kinds.
pub use crate::accounting::vat::balance_kind::VatBalanceKind;

/// One analytics position of an account: the subconto kind (the code the chart stores, which is the
/// code of its catalog) and whether an entry side must fill it. A catalog marker is a required
/// position (its value is `Ref<K>`), `Option<K>` an optional one (`Option<Ref<K>>`).
pub trait Position {
    /// The code of the subconto kind (`counterparty`).
    const KIND: &'static str;
    /// Whether an entry side on the account must fill it.
    const REQUIRED: bool;
    /// The value an entry side gives.
    type Arg;
    /// The stored text of the value (the id); `None` if it is empty.
    fn text(arg: &Self::Arg) -> Option<String>;
    /// Reads a stored text back into a value (the inverse of [`Position::text`]): `Ok(None)` when a
    /// required position is empty, an error when the text is not an id (the books are damaged; it
    /// is not a missing value).
    fn read(text: Option<&str>) -> Result<Option<Self::Arg>>;
}

/// The reference for a stored id; an error if the text is not an id.
fn reference<K: Kind>(text: &str) -> Result<Ref<K>> {
    match kernel::Id::parse(text) {
        Ok(id) => Ok(Ref::new(id)),
        Err(_) => Err(Error::internal(format!(
            "аналітика «{}» проводки: «{text}» не є ідентифікатором",
            <K as Kind>::CODE
        ))),
    }
}

macro_rules! positions {
    ($($k:ty),* $(,)?) => {$(
        impl Position for $k {
            const KIND: &'static str = <$k as Kind>::CODE;
            const REQUIRED: bool = true;
            type Arg = Ref<$k>;
            fn text(arg: &Ref<$k>) -> Option<String> {
                Some(arg.id().to_string())
            }
            fn read(text: Option<&str>) -> Result<Option<Ref<$k>>> {
                text.map(reference).transpose()
            }
        }
        impl Position for Option<$k> {
            const KIND: &'static str = <$k as Kind>::CODE;
            const REQUIRED: bool = false;
            type Arg = Option<Ref<$k>>;
            fn text(arg: &Option<Ref<$k>>) -> Option<String> {
                arg.map(|r| r.id().to_string())
            }
            fn read(text: Option<&str>) -> Result<Option<Option<Ref<$k>>>> {
                Ok(Some(text.map(reference).transpose()?))
            }
        }
    )*};
}

positions!(
    Counterparty,
    Contract,
    Item,
    Warehouse,
    FixedAsset,
    ExpenseItem,
    Division,
    EquityMovement,
    IncomeItem,
    CashFlowItem,
    Term,
    ReceivableItem,
    BankAccount,
    CashDesk,
    Employee,
    Tax,
    VatBalanceKind,
    Deferral,
);

/// The analytics of an account: `()` for no subconto, or a tuple of one to three [`Position`]s in
/// chart order. `Args` is what an entry side gives: nothing, the value of the single position, or a
/// tuple of the values.
pub trait Analytics {
    /// The subconto kinds in their order (the `subconto` of the chart).
    const KINDS: &'static [&'static str];
    /// Whether each position is required.
    const REQUIRED: &'static [bool];
    /// The values of an entry side.
    type Args;
    /// The stored subconto of an entry side (`GlEntry::dr_sub` / `cr_sub`).
    fn texts(args: &Self::Args) -> [Option<String>; 3];
    /// The values of the stored subconto of an entry side ([`Analytics::texts`] read back):
    /// `Ok(None)` when a required position is empty; an error when a stored value is not an id.
    fn read(subs: &[Option<String>; 3]) -> Result<Option<Self::Args>>;
}

/// The stored text at `i`.
fn at(subs: &[Option<String>; 3], i: usize) -> Option<&str> {
    subs.get(i).and_then(Option::as_deref)
}

impl Analytics for () {
    const KINDS: &'static [&'static str] = &[];
    const REQUIRED: &'static [bool] = &[];
    type Args = ();
    fn texts(_: &()) -> [Option<String>; 3] {
        Default::default()
    }
    fn read(_: &[Option<String>; 3]) -> Result<Option<()>> {
        Ok(Some(()))
    }
}

impl<A: Position> Analytics for (A,) {
    const KINDS: &'static [&'static str] = &[A::KIND];
    const REQUIRED: &'static [bool] = &[A::REQUIRED];
    type Args = A::Arg;
    fn texts(a: &A::Arg) -> [Option<String>; 3] {
        [A::text(a), None, None]
    }
    fn read(subs: &[Option<String>; 3]) -> Result<Option<A::Arg>> {
        A::read(at(subs, 0))
    }
}

impl<A: Position, B: Position> Analytics for (A, B) {
    const KINDS: &'static [&'static str] = &[A::KIND, B::KIND];
    const REQUIRED: &'static [bool] = &[A::REQUIRED, B::REQUIRED];
    type Args = (A::Arg, B::Arg);
    fn texts((a, b): &(A::Arg, B::Arg)) -> [Option<String>; 3] {
        [A::text(a), B::text(b), None]
    }
    fn read(subs: &[Option<String>; 3]) -> Result<Option<(A::Arg, B::Arg)>> {
        let (Some(a), Some(b)) = (A::read(at(subs, 0))?, B::read(at(subs, 1))?) else {
            return Ok(None);
        };
        Ok(Some((a, b)))
    }
}

impl<A: Position, B: Position, C: Position> Analytics for (A, B, C) {
    const KINDS: &'static [&'static str] = &[A::KIND, B::KIND, C::KIND];
    const REQUIRED: &'static [bool] = &[A::REQUIRED, B::REQUIRED, C::REQUIRED];
    type Args = (A::Arg, B::Arg, C::Arg);
    fn texts((a, b, c): &(A::Arg, B::Arg, C::Arg)) -> [Option<String>; 3] {
        [A::text(a), B::text(b), C::text(c)]
    }
    fn read(subs: &[Option<String>; 3]) -> Result<Option<(A::Arg, B::Arg, C::Arg)>> {
        let (Some(a), Some(b), Some(c)) = (
            A::read(at(subs, 0))?,
            B::read(at(subs, 1))?,
            C::read(at(subs, 2))?,
        ) else {
            return Ok(None);
        };
        Ok(Some((a, b, c)))
    }
}
