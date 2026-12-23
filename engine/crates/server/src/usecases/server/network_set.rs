//! `server.network.set {enabled, hostnames?, idleHours?}`: switches local network access on or off
//! (applied after a restart). Allowed only from the computer that runs the program, with the server
//! administrator password (`serverPassword`). A setting given by an environment variable
//! (`crate::config`, `fixedByEnvironment` in `server.network.get`) is not changed: passing the same
//! value is fine, any other value is an error on that field naming the variable, and
//! `settings.json` keeps its own value.

use engine::Error;
use engine::usecase::Consent;
use serde_json::json;

use crate::config::names;
use crate::paths::Settings;
use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct NetworkSetInput {
        enabled: ["required", "boolean"],
        hostnames: {"list_of": ["trim", "string", {"max_length": 63}]},
        idleHours: ["positive_integer", {"max_number": 168}],
    }
}

/// Whether the program must be restarted for the setting to apply.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NetworkSetOutput {
    pub restart_required: bool,
}

#[derive(Default)]
pub struct NetworkSet;

impl ServerUseCase for NetworkSet {
    const NAME: &'static str = "server.network.set";
    const ACCESS: crate::usecases::ServerAccess =
        crate::usecases::ServerAccess::ServerAdmin(crate::usecases::Origin::Local);
    const CONSENT: Consent = Consent::Ask(
        "Змінити мережевий доступ до програми: інші комп'ютери зможуть (або перестануть) підключатися",
    );
    const DESCRIPTION: &'static str =
        "Увімкнути або вимкнути доступ з локальної мережі (після перезапуску)";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("enabled", "Мережевий доступ"),
        ("hostnames", "Додаткові імена комп'ютера"),
        ("idleHours", "Завершувати неактивний сеанс через, год"),
    ];
    type Input = NetworkSetInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Record);
    type Output = NetworkSetOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: NetworkSetInput,
        ctx: &mut Ctx<'_>,
    ) -> Result<NetworkSetOutput, Error> {
        // The dispatcher has checked both this computer and the server administrator password
        // (`ServerAccess::ServerAdmin(Origin::Local)`).
        let layout = ctx.services().bases()?.layout().clone();
        let fixed = ctx.services().server().network_env;
        let mut settings = Settings::load(&layout);
        let before = settings.network.clone();
        let acting = fixed.apply(&before);
        match fixed.enabled {
            None => settings.network.enabled = input.enabled,
            Some(_) if input.enabled == acting.enabled => {}
            Some(_) => return Err(by_environment("enabled", names::NETWORK)),
        }
        if let Some(h) = input.hostnames {
            let mut list: Vec<String> = h
                .into_iter()
                .flatten()
                .map(|n| n.to_lowercase())
                .filter(|n| !n.is_empty())
                .collect();
            list.dedup();
            match fixed.hostnames {
                None => settings.network.hostnames = list,
                Some(_) if list == acting.hostnames => {}
                Some(_) => return Err(by_environment("hostnames", names::ALLOW_HOSTS)),
            }
        }
        if let Some(h) = input.idle_hours {
            // 1–168 by the rules of the field above
            let hours =
                u32::try_from(h).map_err(|_| Error::field("idleHours", "Від 1 до 168 годин"))?;
            match fixed.idle_hours {
                None => {
                    settings.network.idle_hours = hours;
                    ctx.services().auth.set_idle_hours(hours);
                }
                Some(_) if hours == acting.idle_hours => {}
                Some(_) => {
                    return Err(by_environment("idleHours", names::SESSION_IDLE_HOURS));
                }
            }
        }
        settings
            .save(&layout)
            .map_err(|e| Error::internal(format!("settings.json не записано: {e}")))?;
        tracing::info!(enabled = input.enabled, "змінено мережевий доступ");
        // Writes to the server journal, since this is a server action, not a database one.
        ctx.services().bases()?.record(
            &crate::catalog::journal::Event::of_call(
                crate::catalog::journal::Action::NetworkChanged,
                ctx.caller(),
                ctx.who(),
            )
            .details(json!({"before": before, "after": settings.network})),
        );
        if let Some(s) = ctx.who().cloned() {
            let details = json!({"before": before, "after": settings.network});
            let base = s.base.clone();
            let app = ctx.app();
            ctx.with_base(&base, |conn| {
                app.write_base_event(conn, &s.actor(), "server.network.set", "NETWORK", details)
            })?;
        }
        Ok(NetworkSetOutput {
            restart_required: fixed.apply(&settings.network).enabled
                != ctx.services().server().lan_active,
        })
    }
}

/// The error for changing a setting that the environment gives.
fn by_environment(field: &str, variable: &str) -> Error {
    Error::field(
        field,
        format!(
            "Задано змінною оточення {variable}: змінюється там, де запускають програму (і після перезапуску), а не тут"
        ),
    )
}
