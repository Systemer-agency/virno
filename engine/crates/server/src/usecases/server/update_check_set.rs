//! `server.updateCheck.set {enabled?, postpone?}`: the user at the computer of `ledgerd app`
//! switches the new version check on or off (`settings.json` → `updateCheck.enabled`; when switched
//! on, it checks immediately if due) or postpones the notice for version `postpone` («Пізніше»: not
//! shown again until the next program start; the header mark and «Про програму» stay).

use std::sync::Arc;

use engine::Error;
use engine::usecase::AgentPolicy;

use crate::usecases::{Ctx, Done, ServerUseCase};

engine::input! {
    pub struct UpdateCheckSetInput {
        enabled: "boolean",
        postpone: ["trim", "string", {"max_length": 64}],
    }
}

#[derive(Default)]
pub struct UpdateCheckSet;

impl ServerUseCase for UpdateCheckSet {
    const NAME: &'static str = "server.updateCheck.set";
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::Local;
    const DESCRIPTION: &'static str =
        "Увімкнути чи вимкнути перевірку нових версій або відкласти повідомлення про версію";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("enabled", "Перевіряти нові версії"),
        ("postpone", "Версія, про яку нагадати пізніше"),
    ];
    const EFFECT: engine::usecase::Effect = engine::usecase::Effect::Preferences;
    /// Only a person: what the program requests from the network is theirs to decide.
    const AGENT: AgentPolicy = AgentPolicy::Never;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::None);
    type Input = UpdateCheckSetInput;
    type Output = Done;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: UpdateCheckSetInput, ctx: &mut Ctx<'_>) -> Result<Done, Error> {
        super::desktop_only(ctx, Self::NAME)?;
        let Some(updates) = ctx.services().updates() else {
            return Err(Error::business(
                "Ця збірка програми не перевіряє нових версій",
            ));
        };
        if let Some(enabled) = input.enabled {
            updates
                .set_enabled(enabled)
                .map_err(|e| Error::business(format!("Налаштування не записано: {e}")))?;
            if enabled {
                // When switched on, the job checks immediately if due (a job already in the queue
                // is reused and moved to the earlier time).
                ctx.services()
                    .jobs
                    .submit(crate::update_check::Job::new(Arc::clone(&updates)));
            }
        }
        if let Some(version) = input.postpone.filter(|v| !v.is_empty()) {
            updates.postpone(&version);
        }
        Ok(Done::ok())
    }
}
