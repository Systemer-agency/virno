//! An amount of a norm of the legislation where a rate is expected: the key of a parameter knows
//! the type of its value, the minimum wage is an
//! `Amount`.
use engine::norms::keys as norms;

fn rate(_: engine::kernel::Percent) {}

fn f(ctx: &engine::ReadCtx<'_>, date: engine::kernel::Date) -> engine::Result<()> {
    rate(norms::MIN_WAGE.on(ctx, date)?);
    Ok(())
}

fn main() {}
