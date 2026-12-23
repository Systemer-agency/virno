//! What the module adds to the application besides its accounting (the server and the demo
//! templates name no module, the module contributes):
//!
//! * the group of its forms in the catalogue of the print samples («Закриття періоду і звітність»,
//!   `print::samples::SampleGroups`);
//! * the sample documents of the operation equated to the withdrawal of capital and of the return
//!   under it, made on demand on top of the demo year (`print::samples::on_demand`); the demo
//!   company is not a Дія Сіті resident on the special conditions, so both are drafts;
//! * a part of the volume databases of the trading and production companies that writes the
//!   decision not to apply the tax differences into the module's section of the policy, which the
//!   demo application crate puts into the template's policy;
//! * a part of the production company that writes its quarterly profit tax period into the same
//!   section (`closing.profitTaxPeriod`);
//! * its membership in the sole proprietor template (`engine::demo::DemoMembers`), for which it
//!   writes no part.

use std::collections::BTreeMap;

use engine::demo::DemoPart;
use engine::prelude::*;
use engine::typed::Kind;

use super::demo_policy::{no_differences_decision, quarterly_profit_tax};
use super::samples_capital_tax::{capital_withdrawal, capital_withdrawal_return};
use crate::documents::{CapitalWithdrawal, CapitalWithdrawalReturn};

/// The trading company with and without the shop: their policy is set by the part of order 30
/// of the application crate, after the section of the trading module (20).
const TRADE: [&str; 2] = ["demo_trade", "demo_trade_retail"];
/// The bakery: its policy is set by the part of order 20, after the section of the production
/// module (10).
const PRODUCTION: &str = "demo_production";
/// The sole proprietor of the 3rd group.
const FOP3: &str = "demo_fop3";

pub(crate) fn contribute(m: &mut ModuleBuilder<'_>) {
    m.contribute::<print::samples::SampleGroups>(print::samples::group(
        "Закриття періоду і звітність",
    ));
    m.contribute::<print::samples::Samples>(print::samples::on_demand(
        &[CapitalWithdrawal::CODE],
        |ctx, org, year| {
            Ok(BTreeMap::from([(
                CapitalWithdrawal::CODE,
                capital_withdrawal(ctx, org, year)?,
            )]))
        },
    ));
    m.contribute::<print::samples::Samples>(print::samples::on_demand(
        &[CapitalWithdrawalReturn::CODE],
        |ctx, org, year| {
            Ok(BTreeMap::from([(
                CapitalWithdrawalReturn::CODE,
                capital_withdrawal_return(ctx, org, year)?,
            )]))
        },
    ));
    // The sole proprietor template has no part from this module, but every month it closes includes
    // the module's inputs in its fingerprint (`closing/inputs.rs`).
    m.contribute::<engine::demo::DemoMembers>(engine::demo::member(
        FOP3,
        "входи відбитку закритого місяця",
    ));
    let label = "Обсяг: рішення не застосовувати податкові різниці";
    for t in TRADE {
        m.demo(DemoPart::setup(t, 25, label, no_differences_decision).volume());
    }
    m.demo(DemoPart::setup(PRODUCTION, 15, label, no_differences_decision).volume());
    m.demo(DemoPart::setup(
        PRODUCTION,
        12,
        "Квартальний звітний період з податку на прибуток",
        quarterly_profit_tax,
    ));
}
