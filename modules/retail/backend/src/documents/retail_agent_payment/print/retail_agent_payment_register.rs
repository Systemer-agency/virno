//! «Реєстр оплат через платіжного агента» (`retail.agent_payment_register`) of
//! `retail.agent_payment`: the buyers' payments that the agent received for the organization that
//! day (Закон № 996-XIV, ст. 9 — the mandatory details of a primary document).

use engine::prelude::*;
use print::correspondence::Correspondence;
use print::data::{self, Col, Table};
use print::{format, words};

use crate::documents::codes::RETAIL_AGENT_PAYMENT;
use crate::documents::retail_agent_payment::{AgentPaymentHeader, AgentPaymentTables};
use crate::model::policy::RetailPolicy;
use crate::print::common::{DOC_TEMPLATE, Form, Summary, document, info, line, section, source};
use engine::typed::{FieldSet, TableSet};

/// Code of «Реєстр оплат через платіжного агента».
pub const AGENT_PAYMENT_REGISTER: &str = "retail.agent_payment_register";

/// «Реєстр оплат через платіжного агента» (`retail.agent_payment`).
pub struct AgentPaymentRegister;

impl PrintForm for AgentPaymentRegister {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            AGENT_PAYMENT_REGISTER,
            "Реєстр оплат через платіжного агента",
        )
        .document(RETAIL_AGENT_PAYMENT)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Реєстр оплат через платіжного агента";
        let doc = document(input, title)?;
        let h = AgentPaymentHeader::read_draft(&doc.header).strict()?;
        let rows = AgentPaymentTables::read_draft(&doc.tables)
            .strict()?
            .buyer_payments;
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        let mut form = Form::document(ctx, doc, title)?;
        let mut t = Table::new(vec![
            Col::center("№"),
            Col::center("Замовлення"),
            Col::text("Покупець", 2),
            Col::text("Договір", 2),
            Col::number("Сума"),
        ]);
        t.numbers = true;
        let mut total = Amount::ZERO;
        for (i, r) in rows.iter().enumerate() {
            // saturate: a blank value reads as its default; the document invariants reject fields
            // that must not be blank
            let amount = r.amount.unwrap_or_default();
            total += amount;
            let name = |id: Option<String>| -> Result<String> {
                Ok(match id {
                    Some(id) => ctx.repr(&id)?,
                    None => String::new(),
                })
            };
            t.row(vec![
                (i + 1).to_string(),
                // saturate: a blank value reads as its default; the document invariants reject fields
                // that must not be blank
                r.order.clone().unwrap_or_default(),
                name(r.counterparty.map(|c| c.to_string()))?,
                name(r.contract.map(|c| c.to_string()))?,
                format::amount(amount),
            ]);
        }
        t.bold_row(vec![
            String::new(),
            String::new(),
            "Разом".into(),
            String::new(),
            format::amount(total),
        ]);
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        let repr = |id: Option<String>| -> Result<String> {
            Ok(match id {
                Some(id) => ctx.repr(&id)?,
                None => String::new(),
            })
        };
        form.info = info(&[
            ("Платіжний агент", repr(h.agent.map(|a| a.to_string()))?),
            (
                "Договір з агентом",
                repr(h.agent_contract.map(|a| a.to_string()))?,
            ),
        ]);
        form.statement = Some(
            "Покупці оплатили платіжному агентові замовлення, перелічені нижче. До зарахування коштів на рахунок організації це вимога до агента, а не перша подія ПДВ (п. 187.1 «а» ПКУ)."
                .to_string(),
        );
        form.sections = vec![section(None, &t, vec![])];
        form.words = Some(words::words_uah(total));
        form.words_label = Some("Усього оплат".into());
        let account = policy.payment_agent_account();
        // The payments of the customers through the agent: Дт the agent account Кт 361 / 681 by the
        // entries of the document.
        let entries = Correspondence::document_selected(ctx, doc, |e| e.dr == account)?;
        form.summaries = Some(vec![Summary::new(
            "Відображення в обліку",
            vec![line(
                &entries.labelled("Оплати покупців через агента"),
                format::amount(entries.total()),
            )],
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
