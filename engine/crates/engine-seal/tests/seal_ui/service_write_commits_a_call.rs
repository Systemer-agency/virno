//! A service write (an event of a database, of a user, of a password) has its own transaction and
//! its own proof, `ServiceWrite`; the transaction of a call does not accept it, so a service write
//! commits nothing of a call, least of all of a dry run, bypassing the calculators and the rules of
//! the books.
use engine::platform::api::rpc::service::ServiceWrite;
use engine::platform::api::rpc::tx::{CallTx, Called, Ending};

fn commit<'id>(tx: &CallTx<'id>, write: ServiceWrite<'id>) -> Ending<'id, Called> {
    tx.commit(write)
}

fn main() {
    let _ = commit;
}
