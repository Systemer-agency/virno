//! `presence.set {object?, mode?}`: what the window of this session has open, `document:<id>` or
//! `catalog:<id>`, to `view` (the default) or to `edit`; without `object`, nothing (the mark of the
//! session is removed). The others read it with `changes.since {watch}`. It is a read: the mark
//! lives in the memory of the process ([`super::PresenceBoard`]), and the database is not written.

use serde::Serialize;

use crate::error::{Error, Result};
use crate::usecase::Query;

use super::PresenceMode;

crate::input! {
    #[derive(Debug)]
    pub struct PresenceSetInput {
        object: ["trim", "string", {"max_length": 80}],
        mode: {"one_of": PresenceMode},
    }
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct PresenceSetOutput {
    pub ok: bool,
}

pub struct PresenceSet;

impl Query for PresenceSet {
    const NAME: &'static str = "presence.set";
    /// Anyone who has logged in can mark what they have open; `changes.since` shows the presence
    /// only on the objects the caller can read.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str =
        "Що відкрито в цьому вікні: документ або елемент довідника, перегляд чи редагування";
    const DETAILS: &'static str = concat!(
        "Кожні ",
        heartbeat_secs!(),
        " с з видимого вікна; позначка живе ",
        ttl_secs!(),
        " с, без object знімається. Інші бачать її в changes.since {watch}."
    );
    const AUDIENCE: crate::usecase::Audience = crate::usecase::Audience::Client;
    /// An agent has no window: the presence is of the people.
    const AGENT: crate::usecase::AgentPolicy = crate::usecase::AgentPolicy::Never;
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("object", "Відкритий об'єкт"), ("mode", "Режим")];
    /// The mark lives on the board of the process; the only database read is one key read (its
    /// generation).
    type Speed = crate::usecase::Fast;
    type Input = PresenceSetInput;
    type Output = PresenceSetOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: PresenceSetInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Self::Output> {
        let object = input.object.filter(|o| !o.is_empty());
        if let Some(o) = &object {
            let valid = o.split_once(':').is_some_and(|(kind, id)| {
                matches!(kind, "document" | "catalog") && kernel::Id::parse(id).is_ok()
            });
            if !valid {
                return Err(Error::field(
                    "object",
                    "Очікується «document:<ідентифікатор>» або «catalog:<ідентифікатор>»",
                ));
            }
        }
        // Without a login session (login optional) there is nobody to show.
        if let Some(session) = ctx.actor().session_id.as_deref() {
            // saturate: an optional parameter: view unless edit is requested
            let mode = input.mode.map_or(PresenceMode::View, |m| m.get()).code();
            ctx.presence_set(
                session,
                object.as_deref(),
                mode,
                crate::Stamp::now().moment(),
            )?;
        }
        Ok(PresenceSetOutput { ok: true })
    }
}
