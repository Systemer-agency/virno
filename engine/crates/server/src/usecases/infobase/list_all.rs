//! `infobase.listAll {serverPassword}`: every database of the data directory, for the server
//! administrator. «Керування базами» on the login screen reads it on a server that shows no
//! database before the login (`OBLIK_LOGIN_BY_NAME`, [`crate::usecases::auth::lists_hidden`]);
//! elsewhere `infobase.list` answers anyone.

use engine::Error;

use super::list::{ListOutput, listed};
use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct ListAllInput {}
}

#[derive(Default)]
pub struct ListAll;

impl ServerUseCase for ListAll {
    const NAME: &'static str = "infobase.listAll";
    const ACCESS: crate::usecases::ServerAccess =
        crate::usecases::ServerAccess::ServerAdmin(crate::usecases::Origin::Any);
    const DESCRIPTION: &'static str = "Список усіх баз теки даних для адміністратора програми";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const READ_ONLY: bool = true;
    const AGENT: engine::usecase::AgentPolicy = engine::usecase::AgentPolicy::Never;
    type Input = ListAllInput;
    type Output = ListOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, _input: ListAllInput, ctx: &mut Ctx<'_>) -> Result<ListOutput, Error> {
        listed(ctx, None)
    }
}
