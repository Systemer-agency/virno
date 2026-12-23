//! What the module gives «Потребує уваги» on its section's page (plan «Робоче місце ділянки»): its
//! signals ([`signals`]; wage payment deadlines in [`pay`]; the terms of contracts, probation and
//! reservation in [`staff`]).

mod pay;
mod signals;
mod staff;

pub(crate) fn register(m: &mut engine::ModuleBuilder<'_>) {
    signals::register(m);
    pay::register(m);
    staff::register(m);
}
