//! `infobase.reveal {id}`: opens the database directory in the OS file manager (Explorer, Finder,
//! the XDG file manager).

use engine::Error;

use crate::usecases::{Ctx, Done, ServerUseCase};

engine::input! {
    pub struct RevealInput {
        id: ["trim", "required", "string"],
    }
}

#[derive(Default)]
pub struct Reveal;

impl ServerUseCase for Reveal {
    const NAME: &'static str = "infobase.reveal";
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::InBase(
        &engine::access::ADMIN_BASES,
        crate::usecases::Origin::Local,
    );
    const EFFECT: engine::usecase::Effect = engine::usecase::Effect::External;
    const DESCRIPTION: &'static str = "Відкриває теку бази у файловому менеджері";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Input = RevealInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::None);
    type Output = Done;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: RevealInput, ctx: &mut Ctx<'_>) -> Result<Done, Error> {
        let dir = ctx.services().bases()?;
        let entry = dir.entry(&input.id)?;
        let file = dir.layout().resolve(&entry.file);
        crate::desktop::reveal(&file)
            .map_err(|e| Error::business(format!("Теку бази не відкрито: {e}")))?;
        Ok(Done::ok())
    }
}
