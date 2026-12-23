//! `server.consent.get {}`: whether the user at this computer is asked for the first-start consent
//! of a downloadable build (`crate::consent`), and which text number they accepted. The client owns
//! the text and its number: it shows the notice while `required` is set and `acceptedVersion` is
//! below the number of its text.

use engine::Error;
use engine::usecase::NoInput;
use schemars::JsonSchema;
use serde::Serialize;

use crate::paths::Settings;
use crate::usecases::{Ctx, ServerUseCase};

/// The first-start consent.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConsentState {
    /// Whether the build asks the caller for consent: a downloadable build and the user at the
    /// computer of `ledgerd app`. If `false`, the client asks nothing (another build, or a
    /// colleague over the network).
    pub required: bool,
    /// The number of the text accepted on this installation; absent if none yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accepted_version: Option<u32>,
}

#[derive(Default)]
pub struct ConsentGet;

impl ServerUseCase for ConsentGet {
    const NAME: &'static str = "server.consent.get";
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::Anonymous;
    const DESCRIPTION: &'static str =
        "Згода першого запуску: чи питає її збірка і який номер тексту прийнято";
    const READ_ONLY: bool = true;
    type Input = NoInput;
    type Output = ConsentState;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, _input: NoInput, ctx: &mut Ctx<'_>) -> Result<ConsentState, Error> {
        let required = ctx.services().server().consent_asked && ctx.is_this_computer();
        let accepted_version = if required {
            let layout = ctx.services().bases()?.layout().clone();
            Settings::load(&layout).consent.map(|c| c.version)
        } else {
            None
        };
        Ok(ConsentState {
            required,
            accepted_version,
        })
    }
}
