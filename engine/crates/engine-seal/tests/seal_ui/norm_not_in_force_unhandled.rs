//! A norm that did not exist before a certain law («норма не діє») is read as `Option`: the code
//! cannot take its value without the branch «не діє», and no fallback number stands in for a
//! missing version.
use engine::norms::keys::{NotInForce, Norm, def};

const VOD_HOURS: Norm<engine::kernel::Hours, NotInForce> = Norm::hours(def(
    "vod_hours",
    "Давність е-ВОД, годин",
    engine::norms::NormKind::Integer,
    None,
))
.or_not_in_force();

fn hours(ctx: &engine::ReadCtx<'_>, date: engine::kernel::Date) -> engine::Result<engine::kernel::Hours> {
    VOD_HOURS.on(ctx, date)
}

fn main() {
    let _ = hours;
}
