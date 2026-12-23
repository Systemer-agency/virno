//! `engine.costing_requests_valued`: every costing request of a posted document is valued, that is,
//! the provider of the costing protocol has written the issue (or, for a customer return, the
//! receipt) of its whole quantity in the valued register of the request.
//!
//! **Basis.** НП(С)БО 9 «Запаси» п. 16: the cost of every unit of inventories that leaves is
//! determined by the method of the accounting policy. A document that issues goods gets the cost of
//! everything it issues, not of a part (a request left unvalued would leave the goods on the
//! register and on the stock account while the document says they have left).
//!
//! **What is checked.** For every request of the recorder with a positive quantity, Σ quantity of
//! the `inventory.costing` movements on the request's line in its register equals the requested
//! quantity. These movements are the expenses for an issue, a transfer, an issue of a batch or an
//! issue received as another item, and the receipts for a customer return (`returnOf`). A
//! revaluation to the net realisable value writes only the change of the amount and is not counted.
//! An application without a calculator that values requests (a module tested alone) has no such
//! recorder in the rules (`integrity::run::recorder_data`).

use std::collections::BTreeMap;

use kernel::Qty;
use serde_json::json;

use super::super::costing::{COSTING, RETURN_OF, REVALUE};
use crate::accounting::invariants::SINCE;
use crate::error::Result;
use crate::platform::integrity::{
    Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RecorderData,
    RuleMeta,
};

/// Code of the rule.
pub const COSTING_REQUESTS_VALUED: &str = "engine.costing_requests_valued";

/// See the module documentation.
pub struct CostingRequestsValued;

impl Invariant for CostingRequestsValued {
    fn code(&self) -> &str {
        COSTING_REQUESTS_VALUED
    }

    fn label(&self) -> &str {
        "Кожен запит собівартості документа оцінено на всю кількість"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 9 «Запаси» п. 16 (собівартість кожної одиниці запасів, що вибуває, — за методом облікової політики)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    /// An L2 rule of the stock service and the port `CostingProvider` (`Cm·Bug`: only the provider
    /// writes the valuation, so the accountant cannot leave a request unvalued). The requests are
    /// rows of a separate table, so the rule looks at every recorder.
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("НП(С)БО 9 «Запаси»", "п. 16", 2023, 1, 1))
            .area("stock")
            .level(Level::L2)
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerRecorder)
            .legal_paths(&["opening_balance", "manual_operation"])
            .violation_test(
                "engine/crates/engine/tests/it/integrity_stock_rules.rs::a_costing_request_left_unvalued_is_rolled_back",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let requests = ctx.recorder_costing_requests(&doc.id)?;
        if requests.is_empty() {
            return Ok(());
        }
        let app = ctx.read.app();
        // Maps (register, line, sign) to the quantity moved by the costing calculator.
        let mut valued: BTreeMap<(&str, i64, i8), Qty> = BTreeMap::new();
        for m in doc.movements.iter().filter(|m| m.source == COSTING) {
            let Some(v) = super::super::valued::valued_register(app, &m.register) else {
                continue;
            };
            *valued
                .entry((m.register.as_str(), m.line_no, m.sign))
                .or_insert(Qty::ZERO) += m.row.qty(v.qty)?;
        }
        for r in requests.iter() {
            let req = &r.request;
            let attr = |k: &str| req.attrs.as_ref().and_then(|a| a.get(k)).is_some();
            if !req.qty.is_positive() || attr(REVALUE) {
                continue;
            }
            let sign = if attr(RETURN_OF) { 1 } else { -1 };
            let got = valued
                .get(&(req.register.as_str(), req.line_no, sign))
                .copied()
                // saturate: a request without a quantity has none
                .unwrap_or(Qty::ZERO);
            if got == req.qty {
                continue;
            }
            let label = app
                .register_def(&req.register)
                // saturate: a register without a definition is named by its code
                .map_or(req.register.clone(), |d| d.label.clone());
            out.push(
                Finding::new(format!(
                    "Запит собівартості рядка {} ({}: {}) оцінено не на всю кількість: запит {}, у регістрі «{label}» {}",
                    req.line_no,
                    "Номенклатура",
                    ctx.name(&req.item.to_string()),
                    kernel::format_qty_ua(req.qty),
                    kernel::format_qty_ua(got),
                ))
                .key(json!({"line": req.line_no}))
                .magnitude((req.qty - got).decimal().abs())
                .details(json!({
                    "register": req.register,
                    "line": req.line_no,
                    "item": req.item,
                    "requested": req.qty,
                    "valued": got,
                })),
            );
        }
        Ok(())
    }
}
