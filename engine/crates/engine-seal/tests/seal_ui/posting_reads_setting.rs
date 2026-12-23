//! A setting of the program changes no entry: a posting — its
//! `PostingCtx`, any helper on `&dyn PostingReads` — has no reading of a setting. A setting is read
//! from a `ReadCtx` only (a search, a reminder, a warning), so the posting that asks for one does
//! not compile.
use engine::settings::{PerOrg, Setting, about, bounds};

const WINDOW: Setting<engine::kernel::Days> = Setting::days(
    about("probe.window_days", "Вікно пошуку, днів", "Скільки днів шукати документ"),
    60,
    bounds(1, 365),
);

const AHEAD: Setting<engine::kernel::Days, PerOrg> = Setting::days(
    about("probe.ahead_days", "Нагадувати, днів наперед", "За скільки днів нагадувати"),
    7,
    bounds(0, 90),
)
.per_org();

fn post(ctx: &engine::PostingCtx<'_>) -> engine::Result<engine::kernel::Days> {
    WINDOW.get(ctx)
}

fn helper(reads: &dyn engine::PostingReads, org: &engine::kernel::Id) -> engine::Result<engine::kernel::Days> {
    AHEAD.get_for(reads, org)
}

fn main() {
    let _ = (post, helper);
}
