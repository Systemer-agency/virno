//! The tax credit of an incoming tax invoice on the date of the first event (ПКУ п. 198.2). A
//! supplier registers its tax invoice on its own first event, while our payment or our receipt of
//! the goods may be entered in the books later (the bank statement not loaded yet, the act not
//! received). The registration of such an invoice is not rejected (the document gets a warning and
//! `vat.input_within_first_event` a finding). The document books its credit on its date (Дт 641 Кт
//! 644 and the `vat.invoices` movements, source `primary`). The calculator
//! [`crate::calculators::vat_input_credit`] (source `vat.input_credit`) takes back the part that
//! the first event of purchases does not cover on that date (Дт 644 Кт 641) and gives it on the
//! date of the first event that covers it, as it comes into the books. The return reads
//! `vat.invoices` by period, so the credit falls into the month of the first event (рядки 10.x, Д1
//! т. 2.1 by the date of the credit).
//!
//! * [`schedule`]: the credit parts of a contract's invoices (pure FIFO over the first event,
//!   [`schedule::allocate`]);
//! * the calculator `vat.input_credit` (`crate::calculators`) keeps the parts in step with the
//!   first event;
//! * [`rows`]: the movements and the entries of a part.

pub mod rows;
pub mod schedule;
