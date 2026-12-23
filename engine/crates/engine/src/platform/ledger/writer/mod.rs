//! The single way of writing (the no-triggers design): the writers of the groups of tables and what
//! they tell the transaction.
//!
//! **Three kinds of database guarantees, one mechanism each**:
//!
//! * a static invariant of the data: the guards generated from the declarations
//!   ([`store::table::Mutability`]: `RAISE` only, `recursive_triggers=ON` on every connection);
//! * the right to write: the compiler and the lints. The books ([`LedgerWriter`]) are written only
//!   with a token of the posting pipeline, of the derived writer or of a trial ([`LedgerCap`]);
//!   every other group of the core has one writer module ([`store::table::Writer`], lint
//!   `writer-sql`); a module writes its own tables of the tiers `pri` and `led` only inside
//!   [`WriteCtx::write_own`](crate::WriteCtx::write_own), and the guard of the tables rejects any
//!   other statement;
//! * the behaviour of a write: the code of the writer. Every writer notes what it changed in the
//!   events of the transaction ([`TxChanges`]); the seal at commit raises the change counter of
//!   every organization it touched and the marks «the highest change counter dated up to the end of
//!   a month» ([`seal`]), and gives the proof [`Sealed`]; the verdicts are computed after it
//!   ([`WriteCtx::after_seal`](crate::WriteCtx::after_seal)) and stamped with it.
//!
//! No trigger with behaviour and no SQLite hook for a cache: the marks of the fingerprint, the
//! version of the chart of accounts and the life of the tokens are code in their writers.

pub mod author;
pub mod caps;
pub mod changes;
mod costing;
pub mod own;
pub mod seal;

pub use author::Author;
#[cfg(any(test, feature = "test-stubs"))]
pub use caps::TestCap;
pub use caps::{BooksCap, LedgerCap, LedgerWriter};
pub use changes::{ChangeFrom, InputClass, Mark, Scope, Seq, TxChanges};
pub use own::OwnConn;
pub(crate) use own::keyed_by_documents;
pub use seal::{AfterSeal, ChangesPoint, Sealed, SealedCtx};
