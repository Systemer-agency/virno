//! `server.consent.set {version}`: the user at the computer of `ledgerd app` accepted the
//! first-start consent text number `version` (`crate::consent`). It is stored in `settings.json` of
//! the data directory (beside the program for a portable copy) and not asked again until there is a
//! text with a higher number. A number lower than the accepted one changes nothing.

use engine::Error;
use engine::usecase::AgentPolicy;

use crate::consent::ConsentRecord;
use crate::paths::Settings;
use crate::usecases::{Ctx, Done, ServerUseCase};

engine::input! {
    pub struct ConsentSetInput {
        version: ["required", "positive_integer", {"max_number": 100000}],
    }
}

#[derive(Default)]
pub struct ConsentSet;

impl ServerUseCase for ConsentSet {
    const NAME: &'static str = "server.consent.set";
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::Local;
    const DESCRIPTION: &'static str = "Дати згоду першого запуску (номер її тексту)";
    const LABELS: &'static [(&'static str, &'static str)] = &[("version", "Номер тексту згоди")];
    const EFFECT: engine::usecase::Effect = engine::usecase::Effect::Preferences;
    /// Only the person: an agent never accepts on their behalf.
    const AGENT: AgentPolicy = AgentPolicy::Never;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::None);
    type Input = ConsentSetInput;
    type Output = Done;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: ConsentSetInput, ctx: &mut Ctx<'_>) -> Result<Done, Error> {
        super::desktop_only(ctx, Self::NAME)?;
        let version = u32::try_from(input.version)
            .map_err(|_| Error::business("Номер тексту згоди завеликий"))?;
        let layout = ctx.services().bases()?.layout().clone();
        Settings::update(&layout, |s| {
            if s.consent.as_ref().is_some_and(|c| c.version >= version) {
                return;
            }
            s.consent = Some(ConsentRecord {
                version,
                accepted_at: crate::clock::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            });
        })
        .map_err(|e| Error::business(format!("Згоду не записано: {e}")))?;
        Ok(Done::ok())
    }
}
