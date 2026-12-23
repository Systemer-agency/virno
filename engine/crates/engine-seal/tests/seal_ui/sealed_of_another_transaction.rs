//! The proof `Sealed` commits only the
//! transaction it was made in. Two transactions alive at once, on two connections: the proof of the
//! first is not one of the second. The transaction of a call is opened only by `CallTx::scope`,
//! whose body is generic over the brand `'id`, and the brand is invariant, so the compiler cannot
//! take one lifetime for both.
use engine::platform::api::rpc::plan::Lock;
use engine::platform::api::rpc::seal::Sealed;
use engine::platform::api::rpc::tx::{CallTx, Called};
use engine::prelude::*;

fn cross(
    first: &mut rusqlite::Connection,
    second: &mut rusqlite::Connection,
    // Stands for anything that gives the proof of a transaction (`seal::finish` after the handler).
    seal: &dyn for<'id> Fn(&CallTx<'id>) -> Sealed<'id>,
) -> Result<Called> {
    CallTx::scope(first, Lock::Write, |one| {
        let sealed = seal(one);
        let answer = CallTx::scope(second, Lock::Write, |two| Ok(two.commit(sealed)))?;
        Ok(one.rollback_with(answer))
    })
}

fn main() {
    let _ = cross;
}
