//! The API layer: the JSON-RPC dispatcher with the platform methods ([`rpc`]), the use-case
//! framework ([`usecase`]), in-process method calls ([`call`]: `WriteCtx::call_method`,
//! `call_handler`, `dry_call_method`), the OpenRPC document with its discovery levels
//! ([`openrpc`]), explanations of calculated numbers as the API returns them ([`explanation`]) and
//! interface targets: a screen named as data, with its link and visibility ([`target`]).

pub mod access;
pub mod call;
pub mod interactive;
pub mod openrpc;
pub mod rpc;
pub mod target;
pub mod usecase;
