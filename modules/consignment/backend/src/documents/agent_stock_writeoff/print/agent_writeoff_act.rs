//! «Акт списання запасів, що перебувають у комісіонера (переробника)»
//! (`consignment.agent_writeoff_act`), the print form of «Списання запасів у комісіонера
//! (переробника)»: the organization and the counterparty, the contract, the inventories with their
//! cost, the amount the counterparty is to compensate (ЦКУ ст. 1021 for a commission agent;
//! ст. 840, 841 for a processor) and the signatures of both sides (ст. 9 Закону № 996-XIV).

use engine::prelude::*;
use engine::typed::{Kind, TypedRow};
use print::{format, words};

use crate::documents::agent_stock_writeoff::{AgentStockWriteoffHeader, AgentStockWriteoffTables};
use crate::documents::codes::AgentStockWriteoff;
use crate::documents::lines::cost_table;
use crate::print::common::{
    Form, contract_text, counterparty, document, our_signature, their_signature,
};

/// Code of the form.
pub const AGENT_WRITEOFF_ACT: &str = "consignment.agent_writeoff_act";

const TITLE: &str = "Акт списання запасів, що перебувають у комісіонера (переробника)";
const TEMPLATE: &str = include_str!("../../../../templates/agent_writeoff_act.typ");

/// «Акт списання запасів, що перебувають у комісіонера (переробника)».
pub struct AgentWriteoffAct;

impl PrintForm for AgentWriteoffAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(AGENT_WRITEOFF_ACT, TITLE)
            .document(AgentStockWriteoff::CODE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let f = AgentStockWriteoffHeader::F;
        let (table, total) = cost_table(ctx, doc, AgentStockWriteoffTables::F.goods)?;
        // saturate: a blank field of a draft prints as zero, as the form shows it
        let claim = doc.header.read(f.claim_amount)?.unwrap_or_default();
        let mut totals = vec![(
            "Разом списано за собівартістю".to_string(),
            format::amount(total),
        )];
        if claim.is_positive() {
            totals.push((
                "До відшкодування контрагентом".to_string(),
                format::amount(claim),
            ));
        }
        let form = Form {
            title: TITLE.into(),
            parties: vec![
                ("Організація".into(), Some(org.clone())),
                (
                    "Контрагент".into(),
                    counterparty(ctx, doc, doc.header.read(f.counterparty)?)?,
                ),
            ],
            info: vec![(
                "Договір".into(),
                contract_text(ctx, doc.header.read(f.contract)?)?,
            )],
            sections: vec![("Нестача, втрата, псування".into(), table)],
            totals,
            words: words::words_uah(total),
            words_label: "Разом списано на суму".into(),
            signatures: vec![
                our_signature("Від організації", &org),
                their_signature("Від контрагента"),
            ],
            ..Default::default()
        };
        form.source(ctx, doc, TEMPLATE)
    }
}
