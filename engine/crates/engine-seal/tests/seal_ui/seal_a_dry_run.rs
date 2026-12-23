//! A dry run keeps nothing. Its result (`DryOutcome`) has no way to the proof `Sealed`:
//! `seal::finish` takes only what the handler of a kept call has executed (`Executed`), under a
//! plan of `Commit`.
use engine::platform::api::rpc::plan::{CallPlan, Commit};
use engine::platform::api::rpc::run::DryOutcome;
use engine::platform::api::rpc::seal::{self, Sealed};
use engine::prelude::*;

fn keep_a_dry_run<'id>(dry: DryOutcome, plan: &CallPlan<Commit>) -> Result<Sealed<'id>> {
    seal::finish(dry, plan)
}

fn main() {
    let _ = keep_a_dry_run;
}
