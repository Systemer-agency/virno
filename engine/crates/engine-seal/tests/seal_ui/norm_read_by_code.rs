//! A module reads a norm of the legislation by its typed key (`KEY.on(ctx, date)`; the form, the
//! type and the unit of the norm are the key's), never by its code as a string: the readers `norm`,
//! `norm_str`, `norm_version`, `pri_core_norm_versions`, `norm_month`, `norm_series` of `ReadCtx`
//! are the engine's own (the tests read through `engine::testing`).
fn min_wage(ctx: &engine::ReadCtx<'_>, date: engine::kernel::Date) -> engine::Result<String> {
    ctx.norm_str("min_wage", date)
}

fn by_the_trait(
    reads: &dyn engine::PostingReads,
    date: engine::kernel::Date,
) -> engine::Result<bool> {
    Ok(reads.norm_version("fop.limit_mult_g3", date)?.is_some())
}

fn main() {
    let _ = (min_wage, by_the_trait);
}
