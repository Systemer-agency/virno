//! The data «до початку обліку» of a year whose books started after 1 January: what the enterprise
//! had from 1 January to the day before the start of the books, in the previous program.
//!
//! They are data, not entries of the general ledger: the trial balance gets no turnovers that did
//! not happen in the program, and the closing step «Закриття доходів і витрат на 79» does not carry
//! them. The result of those months is already in the opening balance of 79 (or 44), so it is not
//! counted twice.
//!
//! The sources:
//! - the core document «Обороти до початку обліку» (`pre_start_turnovers`): the turnovers of the
//!   accounts of classes 7–9 with their subconto ([`PreStartTurnover`]) and, optionally, the cash
//!   flows by cash flow item ([`PreStartCashFlow`]) and the changes of equity by the columns of
//!   form № 4 ([`PreStartEquity`]). The turnovers of classes 7–9 do not make up forms № 3 and № 4
//!   of the year; without the cash flows, form № 3 of such a year warns (`mid_year`);
//! - the introductory documents of the modules (mod-fop «Вступні дані ЄП», mod-payroll «Вступні
//!   дані ліміту Дія Сіті», «Початкові дані для середнього заробітку»), contributed through the
//!   port [`PreStartSource`]: the module tells the frame what it has, and keeps reading its own
//!   document for its own figures.

use chrono::NaiveDate;
use kernel::{Amount, Id};

use super::YearFrame;
use crate::error::Result;
use crate::posting::PostingReads;

/// What a piece of the data «до початку обліку» is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreStartPart {
    /// The turnovers of the accounts of classes 7–9 (form № 2, the profit tax return).
    Turnovers,
    /// The cash flows by the items of the cash flow (form № 3 / 3-н).
    CashFlows,
    /// The changes of equity by the columns of form № 4.
    Equity,
    /// The introductory data of a module (`code` is the code of its document type).
    Module { code: String },
}

/// A piece of the data «до початку обліку» entered for the year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreStartEntry {
    pub part: PreStartPart,
    /// What the accountant sees: the name of the document and what it covers.
    pub label: String,
    /// The document that holds it (`None` if it is a setting, not a document).
    pub document: Option<Id>,
    /// The last day it covers.
    pub to: NaiveDate,
}

/// A turnover of an account of classes 7–9 before the start of the books.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreStartTurnover {
    /// The leaf account of classes 7–9.
    pub account: String,
    /// The subconto of the account, as stored (the ids of the catalog items).
    pub subs: [Option<String>; 3],
    pub dr: Amount,
    pub cr: Amount,
}

/// A cash flow by an item of the cash flow before the start of the books.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreStartCashFlow {
    /// The cash flow item (the catalog `cash_flow_item`).
    pub item: Id,
    /// Received.
    pub inflow: Amount,
    /// Paid.
    pub outflow: Amount,
}

/// A change of equity by a line and a column of form № 4 before the start of the books.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreStartEquity {
    /// The line of form № 4 (`4100`, `4200`, …).
    pub line: String,
    /// The column of form № 4 (`3` «Зареєстрований капітал» … `9` «Вилучений капітал»).
    pub column: String,
    /// The change: an increase positive.
    pub amount: Amount,
}

/// The data «до початку обліку» of a year, from every source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreStartData {
    /// What has been entered, by source and part.
    pub entries: Vec<PreStartEntry>,
    pub turnovers: Vec<PreStartTurnover>,
    pub cash_flows: Vec<PreStartCashFlow>,
    pub equity: Vec<PreStartEquity>,
}

impl PreStartData {
    /// Something of `part` has been entered.
    pub fn has(&self, part: &PreStartPart) -> bool {
        self.entries.iter().any(|e| &e.part == part)
    }

    /// The debit and credit turnovers of `account` (with its sub-accounts).
    pub fn turnover(&self, account: &str) -> (Amount, Amount) {
        self.turnovers
            .iter()
            .filter(|t| t.account.starts_with(account))
            .fold((Amount::ZERO, Amount::ZERO), |(d, c), t| {
                (d + t.dr, c + t.cr)
            })
    }

    /// Appends the data of another source.
    pub fn extend(&mut self, other: PreStartData) {
        self.entries.extend(other.entries);
        self.turnovers.extend(other.turnovers);
        self.cash_flows.extend(other.cash_flows);
        self.equity.extend(other.equity);
    }
}

/// The port for a module's data «до початку обліку» (`Many`): a module with an introductory
/// document contributes it (`m.contribute::<dyn PreStartSource>(…)`), and the frame tells every
/// form what is there.
#[engine_macros::scoped]
pub trait PreStartSource: Send + Sync {
    /// This source's data for the year of `frame` (empty if nothing was entered). Called only for a
    /// frame with [`YearFrame::mid_year`].
    fn pre_start(&self, ctx: &dyn PostingReads, frame: &YearFrame) -> Result<PreStartData>;
}

impl YearFrame {
    /// The year's data «до початку обліку» from every source: the core document «Обороти до початку
    /// обліку» and the contributions of the modules. Empty for a year covered from 1 January.
    pub fn pre_start(&self, ctx: &dyn PostingReads) -> Result<PreStartData> {
        let mut data = PreStartData::default();
        if !self.mid_year() {
            return Ok(data);
        }
        data.extend(crate::accounting::docs::pre_start_turnovers::data(
            ctx, self,
        )?);
        for source in ctx.contributions::<dyn PreStartSource>() {
            data.extend(source.item().pre_start(ctx, self)?);
        }
        Ok(data)
    }
}
