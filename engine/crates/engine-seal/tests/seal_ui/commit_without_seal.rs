//! A call is committed only with the proof that
//! everything that goes with it was done in its transaction — the handler, the calculators, the
//! rules of the books, the stored answer, the journal, the feed (`Sealed`, from `seal::finish`). An
//! answer in hand is not that proof.
use engine::platform::api::rpc::plan::Lock;
use engine::platform::api::rpc::tx::{CallTx, Called};
use engine::prelude::*;

fn commit(conn: &mut rusqlite::Connection) -> Result<Called> {
    CallTx::scope(conn, Lock::Write, |tx| {
        Ok(tx.commit((Value::Null, Vec::new())))
    })
}

fn main() {
    let _ = commit;
}
