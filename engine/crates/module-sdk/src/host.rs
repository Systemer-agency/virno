//! What module code may ask of the core: a closed list of named calls.
//!
//! A call for the books or core data is the input of a public JSON-RPC method: the same input an
//! external system sends, run by the same use case with the rights of the user who called the
//! module's method or report. A call for the module's own data (its registers) is served by the
//! host from the register's declaration. Every call is data (`Serialize + Deserialize`, tagged
//! `{"call": …, "params": …}`), so a host behind a serialization boundary (WASM) can serve the same
//! list.
//!
//! The type of the host defines what a handler can do: a report and a reading method get a
//! [`ReadHost`], which has no commands; a writing method gets a [`Host`]. Neither can post a
//! document, write the ledger or a core register, or close a period: a module saves a draft
//! document, and the accountant posts it.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::code::ObjectCode;
use crate::query::{LedgerQuery, LedgerRows};
use crate::{Id, NaiveDate, SdkError};

/// The parameters of `catalog.list`: the items of a catalog of the core or of the module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CatalogList {
    /// The code of the catalog (`counterparty`, `projects.role`).
    #[serde(rename = "type")]
    pub catalog: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// The parameters of a call by the id of an object (`catalog.get`, `doc.get`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ById {
    pub id: Id,
}

/// The parameters of `rates.get`: the NBU rate of a currency on a date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct RateOnDate {
    /// The letter code of the currency (`USD`).
    pub currency: String,
    pub date: NaiveDate,
}

/// The records of a register of the module: by the values of some of its dimensions, on a date
/// for a periodic one (the last record not after it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct RegisterRead {
    pub register: ObjectCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<NaiveDate>,
    /// The values of dimensions the records must have, by the codes of the dimensions.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub dimensions: Map<String, Value>,
}

/// A record in one of the module's registers: dimension and resource values, plus a date for a
/// periodic register. A record with the same date and dimensions replaces the earlier one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct RegisterWrite {
    pub register: ObjectCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<NaiveDate>,
    pub dimensions: Map<String, Value>,
    pub resources: Map<String, Value>,
}

/// The parameters of `doc.save` for a draft: the document as the client sends it
/// (`{"doc": {"type": …, "header": …, "tables": …}}`). Saved, never posted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct DraftDocument {
    pub doc: Map<String, Value>,
}

/// The parameters of `catalog.save` for an item of a catalog of the module
/// (`{"type": …, "item": {…}}`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SaveItem {
    #[serde(rename = "type")]
    pub catalog: ObjectCode,
    pub item: Map<String, Value>,
}

/// A reading call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "call", content = "params", rename_all = "camelCase")]
pub enum ReadCall {
    /// `ledger.query.run`.
    LedgerQuery(LedgerQuery),
    /// `catalog.list`.
    CatalogList(CatalogList),
    /// `catalog.get`.
    CatalogGet(ById),
    /// `doc.get`.
    DocumentGet(ById),
    /// `rates.get`.
    Rate(RateOnDate),
    /// Reads records of one of the module's registers.
    RegisterRead(RegisterRead),
}

impl ReadCall {
    /// The public core method whose input this call is; `None` for a call on the module's own data.
    pub fn method(&self) -> Option<&'static str> {
        match self {
            ReadCall::LedgerQuery(_) => Some("ledger.query.run"),
            ReadCall::CatalogList(_) => Some("catalog.list"),
            ReadCall::CatalogGet(_) => Some("catalog.get"),
            ReadCall::DocumentGet(_) => Some("doc.get"),
            ReadCall::Rate(_) => Some("rates.get"),
            ReadCall::RegisterRead(_) => None,
        }
    }
}

/// A writing call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "call", content = "params", rename_all = "camelCase")]
pub enum CommandCall {
    /// `doc.save` of a draft: a document of the core prepared for the accountant (an act of
    /// services from the hours of a project). Never posted by the module.
    DraftDocument(DraftDocument),
    /// `catalog.save` of an item of a catalog of the module.
    SaveItem(SaveItem),
    /// Writes a record to one of the module's registers.
    RegisterWrite(RegisterWrite),
}

impl CommandCall {
    /// The public core method whose input this call is; `None` for a call on the module's own data.
    pub fn method(&self) -> Option<&'static str> {
        match self {
            CommandCall::DraftDocument(_) => Some("doc.save"),
            CommandCall::SaveItem(_) => Some("catalog.save"),
            CommandCall::RegisterWrite(_) => None,
        }
    }
}

/// What a report or a reading method of a module may ask: readings only.
pub trait ReadHost {
    /// Runs a reading call with the user's rights and returns the method's answer.
    fn read(&mut self, call: ReadCall) -> Result<Value, SdkError>;

    /// The business date (Europe/Kyiv) of the call. The host reads the clock and passes the date as
    /// data.
    fn today(&self) -> NaiveDate;
}

/// What a writing method of a module may ask: readings and its commands.
pub trait Host: ReadHost {
    /// Runs a writing call with the rights of the user, inside the transaction of the method.
    fn command(&mut self, call: CommandCall) -> Result<Value, SdkError>;
}

/// Typed versions of the calls, available for every host.
pub trait ReadHostExt: ReadHost {
    /// `ledger.query.run`.
    fn ledger_query(&mut self, query: LedgerQuery) -> Result<LedgerRows, SdkError> {
        read_as(self, ReadCall::LedgerQuery(query))
    }

    /// Runs a reading call and parses its answer as `T`.
    fn read_as<T: DeserializeOwned>(&mut self, call: ReadCall) -> Result<T, SdkError> {
        read_as(self, call)
    }
}

impl<H: ReadHost + ?Sized> ReadHostExt for H {}

fn read_as<T: DeserializeOwned, H: ReadHost + ?Sized>(
    host: &mut H,
    call: ReadCall,
) -> Result<T, SdkError> {
    Ok(serde_json::from_value(host.read(call)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A call is data: its tag names the call, its params are the input of the method.
    #[test]
    fn a_call_is_tagged_data() {
        let call = ReadCall::Rate(RateOnDate {
            currency: "USD".into(),
            date: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
        });
        let wire = serde_json::to_value(&call).unwrap();
        assert_eq!(
            wire,
            json!({"call": "rate", "params": {"currency": "USD", "date": "2026-12-01"}})
        );
        assert_eq!(serde_json::from_value::<ReadCall>(wire).unwrap(), call);
        assert_eq!(call.method(), Some("rates.get"));
    }
}
