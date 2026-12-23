//! The exchange difference
//! of a settled currency debt — a payment, a refund of an advance, a return, the payment of a
//! currency item outside a contract or under a financial contract — is written only by the
//! calculator `fx_settlement` (`engine::fx::debt`), by the final chronology of the item. A posting
//! of a module cannot book it itself: the difference it would book from the book value at the
//! moment of posting stays wrong after a back-dated document; the posting declares only that it
//! settles at the rate of its date (`engine::fx::debt::DebtValue`).
use engine::fx::debt::book_difference;

fn main() {
    let _ = book_difference;
}
