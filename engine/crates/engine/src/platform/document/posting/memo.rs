//! The memo of one read pass of a call ([`CallMemo`]): a value computed from the data of the
//! database (`remember`) is computed once per key while the pass lasts, instead of once per use.
//!
//! **Why.** A read of one document may compute the same thing hundreds of times. Without the memo,
//! the warnings of an incoming tax invoice walk every purchase of ст. 199 ПКУ and compute the share
//! of the taxable supplies for each, that is, the return of the twelve months of the previous year
//! each time: 566 × 12 = 6 792 returns on one opening of the form of `demo_it_diia` (10 s). With
//! the memo, once per year and month.
//!
//! **Not a cache of results**. What is remembered is what the database holds in the snapshot of the
//! pass; the scope ends with the pass ([`CallMemo`] is a guard on the stack), so nothing outlives
//! the call, and the next call reads the database again. Three rules keep it so:
//!
//! * a scope is entered only around a read (the warnings of a form, the walk of the uses of the
//!   goods of п. 198.5 ПКУ, the share of ст. 199 ПКУ), never around a write;
//! * the memo belongs to the connection that entered it: a read through another connection does not
//!   see it;
//! * if anything writes on that connection inside the scope all the same (a nested call of a
//!   method, a savepoint), the memo forgets everything it holds at the next `remember`: the row
//!   counter of the connection (`total_changes`) is compared on every use, so a value read before a
//!   write is never served after it.
//!
//! The first scope of a thread owns the memo; a nested one changes nothing. Without a scope
//! `remember` simply computes.

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::Hash;

use super::PostingReads;
use crate::error::Result;

/// The values of one pass: by the type of the key and the value, then by the key.
struct Memo {
    /// The address of the pass's connection.
    conn: usize,
    /// `total_changes` of that connection when the values were read.
    changes: u64,
    maps: HashMap<TypeId, Box<dyn Any>>,
}

thread_local! {
    static MEMO: RefCell<Option<Memo>> = const { RefCell::new(None) };
}

/// The memo scope of one read pass (module docs): `remember` computes a value once per key until
/// the guard is dropped.
#[must_use = "the memo lives while the guard does"]
pub struct CallMemo {
    owner: bool,
}

impl CallMemo {
    /// Enters the memo for the reads of `reads` until the guard is dropped (a nested scope changes
    /// nothing). Only around code that reads (module docs).
    pub fn enter(reads: &dyn PostingReads) -> CallMemo {
        // The connection keys the memo, it is not read: not an input of a judgement
        // (`verdict::capture::raw`).
        let conn = super::read_ctx(reads).capture_key();
        let (key, changes) = (std::ptr::from_ref(conn).addr(), conn.total_changes());
        let owner = MEMO.with(|m| {
            let mut m = m.borrow_mut();
            if m.is_some() {
                return false;
            }
            *m = Some(Memo {
                conn: key,
                changes,
                maps: HashMap::new(),
            });
            true
        });
        CallMemo { owner }
    }

    /// Runs `f` in its own scope on the connection of `reads`, with the memo of the pass put aside
    /// and restored afterwards. The computation of a remembered read (`platform::verdict::memo`)
    /// captures the classes of the input it reads itself, so it takes no value that another
    /// computation of the call read before it.
    pub(crate) fn isolated<R>(reads: &dyn PostingReads, f: impl FnOnce() -> R) -> R {
        let outer = MEMO.with(|m| m.borrow_mut().take());
        #[repr(transparent)]
        struct Back(Option<Memo>);
        impl Drop for Back {
            fn drop(&mut self) {
                let outer = self.0.take();
                MEMO.with(|m| *m.borrow_mut() = outer);
            }
        }
        let _back = Back(outer);
        let _own = CallMemo::enter(reads);
        f()
    }

    /// Whether a scope of the memo is open on the connection of `reads` (tests).
    pub fn is_open(reads: &dyn PostingReads) -> bool {
        let key = std::ptr::from_ref(super::read_ctx(reads).capture_key()).addr();
        MEMO.with(|m| m.borrow().as_ref().is_some_and(|memo| memo.conn == key))
    }
}

impl Drop for CallMemo {
    fn drop(&mut self) {
        if self.owner {
            MEMO.with(|m| *m.borrow_mut() = None);
        }
    }
}

/// The value of `key`, computed by `compute` once per scope of the memo ([`CallMemo`]) on the
/// connection of `reads`, or every time without a scope. The type of the key names what is computed
/// (one key type per kind of value), and the value is returned as a clone. An error is not
/// remembered.
pub fn remember<K, V>(
    reads: &dyn PostingReads,
    key: K,
    compute: impl FnOnce() -> Result<V>,
) -> Result<V>
where
    K: Hash + Eq + 'static,
    V: Clone + 'static,
{
    let conn = super::read_ctx(reads).capture_key();
    let (addr, changes) = (std::ptr::from_ref(conn).addr(), conn.total_changes());
    let found = MEMO.with(|m| {
        let mut m = m.borrow_mut();
        let memo = m.as_mut().filter(|memo| memo.conn == addr)?;
        // Something has written on the connection since the values were read, so none of them
        // holds.
        if memo.changes != changes {
            memo.maps.clear();
            memo.changes = changes;
        }
        Some(
            memo.maps
                .get(&TypeId::of::<HashMap<K, V>>())
                .and_then(|b| b.downcast_ref::<HashMap<K, V>>())
                .and_then(|map| map.get(&key).cloned()),
        )
    });
    match found {
        // No scope on this connection.
        None => compute(),
        Some(Some(value)) => Ok(value),
        Some(None) => {
            // Computed outside the borrow, since the computation may remember values itself.
            let value = compute()?;
            let changes = conn.total_changes();
            MEMO.with(|m| {
                let mut m = m.borrow_mut();
                if let Some(memo) = m.as_mut().filter(|memo| memo.conn == addr) {
                    // The computation itself wrote, so what it read no longer belongs to the
                    // snapshot.
                    if memo.changes != changes {
                        memo.maps.clear();
                        memo.changes = changes;
                        return;
                    }
                    if let Some(map) = memo
                        .maps
                        .entry(TypeId::of::<HashMap<K, V>>())
                        .or_insert_with(|| Box::new(HashMap::<K, V>::new()))
                        .downcast_mut::<HashMap<K, V>>()
                    {
                        map.insert(key, value.clone());
                    }
                }
            });
            Ok(value)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::testing::TestApp;

    #[derive(Hash, PartialEq, Eq)]
    struct Key(u32);

    /// Inside a scope a key is computed once; without one, every time; after the scope ends, again.
    #[test]
    fn a_value_is_computed_once_per_scope() {
        let t = TestApp::new();
        t.read(|ctx| {
            let calls = Cell::new(0);
            let compute = || {
                calls.set(calls.get() + 1);
                Ok(calls.get())
            };
            assert_eq!(remember(ctx, Key(1), compute)?, 1);
            assert_eq!(remember(ctx, Key(1), compute)?, 2);
            {
                let _memo = CallMemo::enter(ctx);
                assert!(CallMemo::is_open(ctx));
                assert_eq!(remember(ctx, Key(1), compute)?, 3);
                assert_eq!(remember(ctx, Key(1), compute)?, 3);
                // another key, another value
                assert_eq!(remember(ctx, Key(2), compute)?, 4);
                {
                    // A nested scope changes nothing and does not end the memo.
                    let _inner = CallMemo::enter(ctx);
                    assert_eq!(remember(ctx, Key(1), compute)?, 3);
                }
                assert_eq!(remember(ctx, Key(1), compute)?, 3);
            }
            assert!(!CallMemo::is_open(ctx));
            assert_eq!(remember(ctx, Key(1), compute)?, 5);
            Ok(())
        });
    }

    /// A write on the connection inside the scope makes the memo forget what it read.
    #[test]
    fn a_write_inside_the_scope_forgets_the_values() {
        let t = TestApp::new();
        t.read(|ctx| {
            let calls = Cell::new(0);
            let compute = || {
                calls.set(calls.get() + 1);
                Ok(calls.get())
            };
            let _memo = CallMemo::enter(ctx);
            assert_eq!(remember(ctx, Key(1), compute)?, 1);
            assert_eq!(remember(ctx, Key(1), compute)?, 1);
            ctx.conn().execute_batch(
                "CREATE TEMP TABLE memo_probe(x); INSERT INTO memo_probe VALUES (1);",
            )?;
            assert_eq!(remember(ctx, Key(1), compute)?, 2);
            assert_eq!(remember(ctx, Key(1), compute)?, 2);
            Ok(())
        });
    }
}
