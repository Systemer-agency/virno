//! An increase of the price of goods already supplied and the payment of the difference on one
//! date.
//!
//! The first event is a matter of dates, not of the order in which the documents of a day were
//! entered (п. 187.1 ПКУ: «дата»). When the price was raised on the day the difference was paid,
//! the money pays for goods already supplied, so the change of their compensation gives a
//! calculation of adjustment to the tax invoice of the supply (п. 192.1 ПКУ; Порядок № 1307, п. 21,
//! 23), and there is no advance for a future supply to draw up a tax invoice for. The timeline
//! therefore takes the increase before the payments of its date that stand right before it. The
//! cover of the day, and with it the liabilities of the month, are the same in either order; only
//! the tax document differs.
//!
//! The order of the entry stays when a tax invoice on that payment exists already (the adjustment
//! would charge its liabilities again), and when the payment is at another rate than the increase
//! (its tax invoice is then corrected by the adjustment with the code 104).

use engine::prelude::*;
use engine::typed::AnyDocRef;

use super::{ContractKey, Event, EventKind};
use crate::invoices::documents::TAX_INVOICE;
use crate::invoices::documents::generator::existing_for;
use std::collections::BTreeMap;

/// Whether `e` is money of the buyer (its own payment or the one a payment agent holds or credits).
fn is_money(e: &Event) -> bool {
    matches!(
        e.kind,
        EventKind::Payment | EventKind::Held | EventKind::Credit
    )
}

/// Takes every increase of the price of `out` before the payments of its date (the module's rule).
/// The events of each contract are in the order of their moments.
pub(super) fn before_payments(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    out: &mut BTreeMap<ContractKey, Vec<Event>>,
) -> Result<()> {
    for events in out.values_mut() {
        reorder(events, |payment| {
            Ok(!existing_for(ctx, org, TAX_INVOICE, &AnyDocRef(payment))?.is_empty())
        })?;
    }
    Ok(())
}

/// [`before_payments`] of one contract; `invoiced` tells whether a payment has a tax invoice.
pub(super) fn reorder(
    events: &mut [Event],
    mut invoiced: impl FnMut(Id) -> Result<bool>,
) -> Result<()> {
    let mut i = 0;
    while i < events.len() {
        if events[i].adjusts.is_none() {
            i += 1;
            continue;
        }
        let recorder = events[i].recorder;
        let end = i + events[i..]
            .iter()
            .take_while(|e| e.recorder == recorder)
            .count();
        let date = events[i].moment.date;
        let mut start = i;
        while start > 0 {
            let e = &events[start - 1];
            let same_rate = events[i..end].iter().all(|x| x.rate == e.rate);
            if e.moment.date != date || !is_money(e) || !same_rate || invoiced(e.recorder)? {
                break;
            }
            start -= 1;
        }
        if start < i {
            // The increase stands at the moment of the first payment it is taken before: a later
            // stable sort by moments keeps the order.
            let moment = events[start].moment;
            for e in &mut events[i..end] {
                e.moment = moment;
            }
            events[start..end].rotate_right(end - i);
        }
        i = end;
    }
    Ok(())
}
