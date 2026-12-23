//! The exchange difference of currency
//! money written off is written only by the calculator `fx_money` (`engine::fx::money`), by the
//! final chronology of the holder. A posting of a module cannot book it itself — the difference
//! it would book from the balance at the moment of posting stays wrong after a back-dated
//! document.
use engine::fx::money::book_difference;

fn main() {
    let _ = book_difference;
}
