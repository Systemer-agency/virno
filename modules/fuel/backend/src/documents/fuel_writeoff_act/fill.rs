//! The form command «Заповнити за подорожніми листами» of the write-off act (`fuel.writeoffAct.fill`).

use engine::prelude::*;
use engine::typed::{Link, TypedRow};

use super::{ActHeader, ActLine, T, period};
use crate::queries::waybills::posted_waybills;

/// The command «Заповнити за подорожніми листами»: adds a row per posted waybill of the period (and
/// of the vehicle chosen in the act); the recalculation fills in the rest.
pub fn fill(ctx: &ReadCtx<'_>, doc: &mut Document) -> Result<()> {
    let (from, to) = period(doc)?;
    let vehicle = doc.header.read(ActHeader::F.vehicle)?;
    let list = posted_waybills(ctx, &doc.org, from, Some(to), vehicle)?;
    let rows = doc.rows_mut(T.lines.name());
    rows.clear();
    for w in list {
        let mut r = Row::new();
        r.write(ActLine::F.waybill, Link::new(w.id));
        rows.push(r);
    }
    Ok(())
}
