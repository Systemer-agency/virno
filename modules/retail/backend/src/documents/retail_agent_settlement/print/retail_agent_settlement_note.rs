//! «Надходження від платіжного агента» (`retail.agent_settlement_note`) of
//! `retail.agent_settlement`: the accountant's note on the crediting, with the buyers' payments,
//! the fee withheld, the money credited and the entries (Закон № 996-XIV, ст. 9).

use engine::prelude::*;
use print::correspondence::Correspondence;
use print::data::{self, Col, Table};
use print::{format, words};

use crate::documents::codes::RETAIL_AGENT_SETTLEMENT;
use crate::documents::retail_agent_settlement::{AgentSettlementHeader, AgentSettlementTables};
use crate::model::policy::RetailPolicy;
use crate::print::common::{
    DOC_TEMPLATE, Form, Summary, document, entry_line, info, section, source,
};
use engine::typed::{FieldSet, TableSet};

/// Code of «Надходження від платіжного агента».
pub const AGENT_SETTLEMENT_NOTE: &str = "retail.agent_settlement_note";

/// «Надходження від платіжного агента» (`retail.agent_settlement`).
pub struct AgentSettlementNote;

impl PrintForm for AgentSettlementNote {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(AGENT_SETTLEMENT_NOTE, "Надходження від платіжного агента")
            .document(RETAIL_AGENT_SETTLEMENT)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Надходження від платіжного агента";
        let doc = document(input, title)?;
        let h = AgentSettlementHeader::read_draft(&doc.header).strict()?;
        let rows = AgentSettlementTables::read_draft(&doc.tables)
            .strict()?
            .buyer_payments;
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        let account = policy.payment_agent_account();
        let mut form = Form::document(ctx, doc, title)?;
        let repr = |id: Option<String>| -> Result<String> {
            Ok(match id {
                Some(id) => ctx.repr(&id)?,
                None => String::new(),
            })
        };
        let mut t = Table::new(vec![
            Col::center("№"),
            Col::center("Замовлення"),
            Col::text("Покупець", 2),
            Col::text("Договір", 2),
            Col::number("Оплата покупця"),
        ]);
        t.numbers = true;
        let mut gross = Amount::ZERO;
        for (i, r) in rows.iter().enumerate() {
            // saturate: a blank value reads as its default; the document invariants reject fields
            // that must not be blank
            let amount = r.amount.unwrap_or_default();
            gross += amount;
            t.row(vec![
                (i + 1).to_string(),
                // saturate: a blank value reads as its default; the document invariants reject fields
                // that must not be blank
                r.order.clone().unwrap_or_default(),
                repr(r.counterparty.map(|c| c.to_string()))?,
                repr(r.contract.map(|c| c.to_string()))?,
                format::amount(amount),
            ]);
        }
        // saturate: a blank value reads as its default; the document invariants reject fields
        // that must not be blank
        let fee = h.withheld_fee.unwrap_or_default();
        let net = gross - fee;
        t.bold_row(vec![
            String::new(),
            String::new(),
            "Разом".into(),
            String::new(),
            format::amount(gross),
        ]);
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        form.info = info(&[
            (
                "Банківський рахунок",
                repr(h.bank_account.map(|a| a.to_string()))?,
            ),
            ("Платіжний агент", repr(h.agent.map(|a| a.to_string()))?),
            (
                "Договір з агентом",
                repr(h.agent_contract.map(|a| a.to_string()))?,
            ),
        ]);
        form.statement = Some(format!(
            "Платіжний агент зарахував на рахунок організації кошти покупців {} за вирахуванням утриманої комісії {}: {}. Податкові зобов'язання — на всю договірну вартість, оплачену покупцями, датою зарахування (п. 187.1 «а», п. 188.1 ПКУ); утримання комісії — залік зустрічної вимоги агента (ЦКУ ст. 601).",
            format::amount(gross),
            format::amount(fee),
            format::amount(net)
        ));
        form.sections = vec![section(None, &t, vec![])];
        form.words = Some(words::words_uah(net));
        form.words_label = Some("Зараховано на рахунок".into());
        // The money credited to the bank account and the fee of the agent, by the entries of the
        // document that credit the agent account.
        let entries = Correspondence::document_selected(ctx, doc, |e| e.cr == account)?;
        form.summaries = Some(vec![Summary::new(
            "Відображення в обліку",
            vec![
                entry_line(
                    &entries,
                    "Зараховано на рахунок",
                    engine::acc::BANK_UAH.code(),
                    account,
                ),
                entry_line(
                    &entries,
                    "Комісія агента",
                    engine::acc::SELLING_EXPENSES.code(),
                    account,
                ),
            ],
        )]);
        let org = form.org.clone();
        if let Some(s) = print::lang::accountant_signature(
            engine::PrintLanguage::Uk,
            "Склав",
            "Prepared by",
            &org,
        ) {
            form.signatures = vec![s];
        }
        source(DOC_TEMPLATE, &form, data::document_file_name(title, doc))
    }
}
