//! A module cannot register a method without its
//! permission. Its use case without `ACCESS` does not compile, and a method whose name is known
//! only at run time (`usecase::method_at_run_time`, one per registered form) takes its access as an
//! argument: there is no form of it without one.
use engine::prelude::*;
use engine::usecase::method_at_run_time;

struct Ping;

impl Query for Ping {
    const NAME: &'static str = "shop.ping";
    const DESCRIPTION: &'static str = "Перевірка";
    type Speed = engine::usecase::Fast;
    type Input = NoInput;
    type Output = bool;

    fn execute(&self, _input: NoInput, _ctx: &dyn engine::InteractiveReads) -> Result<bool> {
        Ok(true)
    }
}

fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(Ping);
    let _ = method_at_run_time::<NoInput, _>(
        "shop.form",
        "Форма",
        true,
        &[],
        |_, _| Ok(Value::Null),
    );
}

fn main() {
    let _ = register;
}
