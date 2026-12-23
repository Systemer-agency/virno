//! A report only reads: its handler gets a `ReadHost`, which has no commands, so a report cannot
//! write a document draft, a register record or a catalog item.
use module_sdk::SdkError;
use module_sdk::host::{CommandCall, RegisterWrite, ReadHost};
use module_sdk::registrar::ReportHandler;
use module_sdk::report::ReportTable;
use serde_json::{Map, Value};

struct Plan;

impl ReportHandler for Plan {
    fn run(&self, host: &mut dyn ReadHost, _params: &Value) -> Result<ReportTable, SdkError> {
        host.command(CommandCall::RegisterWrite(RegisterWrite {
            register: "projects.rate".parse().unwrap(),
            date: None,
            dimensions: Map::new(),
            resources: Map::new(),
        }))?;
        Err(SdkError::internal("—"))
    }
}

fn main() {
    let _ = Plan;
}
