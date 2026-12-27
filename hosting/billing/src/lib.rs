//! The monthly payment for virno: monobank acquiring («Регулярні платежі»).
//!
//! Two programs that share one file and nothing else:
//!
//! - **`virno-pay`** ([`web`], [`desk`], [`bank`], [`store`]) opens the payment page of the bank,
//!   learns from the bank what was charged and keeps until when each client has paid. It alone
//!   knows the token of the bank and never sees the accounting.
//! - **`virno-hosted`** is `ledgerd` of the Community edition with one extension more, [`access`]: it
//!   reads the list of closed databases that `virno-pay` writes and lets nobody work in them.
//!
//! **What the bank says is asked, not believed.** A webhook only tells that something changed (its
//! body is not documented for a subscription): the service checks its signature and then reads the
//! state with a request of its own. The same request is repeated on a schedule, so a lost webhook
//! delays the news and loses nothing.
//!
//! **When in doubt a database stays open.** It is closed only when the bank answered after the end
//! of the paid time and named no newer charge; without the file, the token or the bank nothing
//! closes.
#![forbid(unsafe_code)]

pub mod access;
pub mod bank;
pub mod cli;
pub mod desk;
pub mod packages;
pub mod store;
pub mod web;

/// A moment as seconds since the epoch, the only form of time in this crate and its database.
pub type Moment = i64;

pub const HOUR: Moment = 60 * 60;
pub const DAY: Moment = 24 * HOUR;

/// Now.
pub fn now() -> Moment {
    server::clock::now().timestamp()
}

/// The date of `t` in Kyiv, as people read it: «05.01.2027».
pub fn date_text(t: Moment) -> String {
    chrono::DateTime::from_timestamp(t, 0).map_or_else(String::new, |t| {
        kernel::business_time::date_at(t)
            .format("%d.%m.%Y")
            .to_string()
    })
}

/// `n` random bytes as text.
fn random_text(bytes: &mut [u8]) -> Result<String, String> {
    getrandom::fill(bytes).map_err(|e| format!("випадкових чисел немає: {e}"))?;
    Ok(hex::encode(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_is_the_one_of_kyiv() {
        // 2026-12-31 22:30 UTC is already the new year in Kyiv
        assert_eq!(date_text(1_798_756_200), "01.01.2027");
    }
}
