//! `server.shutdown` (app mode): stops the server as Ctrl+C does. The current request finishes, the
//! WAL is checkpointed, the database is closed and the single-instance lock is released.
//!
//! Available only where the loopback is «this computer» (`crate::profile`). In
//! `ledgerd serve --data-dir` (profile `server`) the method does not exist (-32601): the process
//! runs behind a proxy, where every client would look local, and it stops on SIGTERM, finishing the
//! requests in progress.

use engine::Error;
use engine::usecase::Consent;

use crate::usecases::{Ctx, Done, ServerUseCase};

engine::input! {
    pub struct ShutdownInput {
        force: "boolean",
    }
}

#[derive(Default)]
pub struct Shutdown;

impl ServerUseCase for Shutdown {
    const NAME: &'static str = "server.shutdown";
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::Local;
    const ERRORS: &'static [engine::usecase::ErrorCode] =
        &[engine::usecase::ErrorCode::Refused("OTHER_SESSIONS")];
    const EFFECT: engine::usecase::Effect = engine::usecase::Effect::External;
    const CONSENT: Consent = Consent::Ask("Зупинити програму: усі користувачі втратять з'єднання");
    const DESCRIPTION: &'static str =
        "Завершує роботу програми (режим app); лише з комп'ютера, де її запущено";
    type Input = ShutdownInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::None);
    type Output = Done;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: ShutdownInput, ctx: &mut Ctx<'_>) -> Result<Done, Error> {
        if !ctx.services().server().profile.loopback_is_privileged() {
            return Err(Error::MethodNotFound(format!(
                "Метод «{}» недоступний на сервері (ledgerd serve --data-dir): процес зупиняють сигналом SIGTERM",
                Self::NAME
            )));
        }
        if !ctx.caller().is_local() {
            return Err(Error::business(
                "Програму завершують лише на комп'ютері, де її запущено",
            ));
        }
        let mine = ctx.who().map(|s| s.id.clone());
        let mut others: Vec<_> = Vec::new();
        // A database whose sessions cannot be read (busy) does not count as «nobody there».
        let mut unknown: Vec<String> = Vec::new();
        // Reads the sessions of every database from the databases, not from memory.
        if let Ok(dir) = ctx.services().bases() {
            for b in &dir.registry()?.bases {
                match crate::usecases::infobase::sessions_in(ctx, &b.id) {
                    Ok(list) => {
                        others.extend(list.into_iter().filter(|s| Some(&s.id) != mine.as_ref()))
                    }
                    Err(e) => {
                        tracing::warn!(base = %b.id, "сеанси бази не прочитано: {e}");
                        unknown.push(b.name.clone());
                    }
                }
            }
        }
        let force = input.force == Some(true);
        if !unknown.is_empty() && !force {
            return Err(Error::refused(
                format!(
                    "Не вдалося перевірити, чи працюють у базах: {}. Спробуйте ще раз або завершіть роботу все одно",
                    unknown.join(", ")
                ),
                serde_json::json!({"kind": "OTHER_SESSIONS", "sessions": []}),
            ));
        }
        if !others.is_empty() && !force {
            let names = crate::usecases::session::describe(&others);
            return Err(Error::refused(
                format!(
                    "Зараз у програмі ще працюють користувачі ({}): {names}. Попросіть їх вийти або завершіть роботу все одно",
                    others.len()
                ),
                serde_json::json!({"kind": "OTHER_SESSIONS", "sessions": others.iter().map(|s| serde_json::json!({
                    "id": s.id, "user": {"id": s.user_id, "name": s.user_name}, "since": s.since, "peer": s.peer
                })).collect::<Vec<_>>()}),
            ));
        }
        tracing::info!("завершення роботи на запит користувача");
        ctx.shutdown_requested = true;
        Ok(Done::ok())
    }
}
