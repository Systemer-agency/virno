//! A module that needs another major version of the contract does not compile: the requirement is
//! a constant the compiler evaluates (`sdk_requirement!`).
module_sdk::sdk_requirement!(pub SDK = "2.x");

fn main() {}
