//! `infobase.listAll {serverPassword}`: every database of the data directory, for the server
//! administrator. «Керування базами» on the login screen reads it on a server that shows no
//! database before the login (`OBLIK_LOGIN_BY_NAME`, [`crate::usecases::auth::lists_hidden`]);
//! elsewhere `infobase.list` answers anyone. With it comes the state of the copies outside this
//! server (`crate::offsite`).

use engine::Error;
use serde::Serialize;

use super::BaseView;
use super::list::listed;
use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct ListAllInput {}
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ListAllOutput {
    /// The data directory with the home directory shown as `~`; only for this computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_dir: Option<String>,
    pub bases: Vec<BaseView>,
    /// The copies outside this server; absent where the server knows of none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offsite: Option<crate::offsite::OffsiteCopies>,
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
    type Output = ListAllOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, _input: ListAllInput, ctx: &mut Ctx<'_>) -> Result<ListAllOutput, Error> {
        let list = listed(ctx, None)?;
        let offsite = ctx
            .services()
            .server()
            .offsite_status
            .as_deref()
            .map(|path| crate::offsite::copies(path, crate::clock::now()));
        Ok(ListAllOutput {
            data_dir: list.data_dir,
            bases: list.bases,
            offsite,
        })
    }
}
