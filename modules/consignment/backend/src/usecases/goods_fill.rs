//! `consignment.goods.fill {doc}`: a command of the forms «Звіт комісіонера», «Повернення від
//! комісіонера», «Повернення матеріалів з переробки» and «Списання запасів у комісіонера
//! (переробника)» («Заповнити залишком у комісіонера»). It replaces the goods rows with the balance
//! of `consignment.stock_at_agents` at the agent of the contract on the date of the document, and
//! returns the document recalculated and unsaved.

use engine::access::DocAction;
use engine::kinds::{Contract, Counterparty};
use engine::prelude::*;
use engine::typed::{FieldId, Kind, Ref, TableId, TypedRow};
use engine::usecase::{Access, Rule, Target};
use engine::usecase::{DocInput, ErrorCode};

use super::{FilledDocument, GOODS_FILL};
use crate::documents::agent_stock_writeoff::{AgentStockWriteoffHeader, AgentStockWriteoffTables};
use crate::documents::codes::{
    AgentStockWriteoff, ConsignmentReport, ConsignmentReturn, ProcessingReturn,
};
use crate::documents::common::{Agent, G};
use crate::documents::consignment_report::{ConsignmentReportHeader, ConsignmentReportTables};
use crate::documents::consignment_return::{ConsignmentReturnHeader, ConsignmentReturnTables};
use crate::documents::processing_return::{ProcessingReturnHeader, ProcessingReturnTables};
use crate::queries::agent_stock::agent_items;

/// The types the command fills: the header's deal fields and the goods table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Filled {
    Report,
    Return,
    ProcessingReturn,
    Writeoff,
}

impl Filled {
    const ALL: [Filled; 4] = [
        Filled::Report,
        Filled::Return,
        Filled::ProcessingReturn,
        Filled::Writeoff,
    ];

    fn code(self) -> &'static str {
        match self {
            Filled::Report => ConsignmentReport::CODE,
            Filled::Return => ConsignmentReturn::CODE,
            Filled::ProcessingReturn => ProcessingReturn::CODE,
            Filled::Writeoff => AgentStockWriteoff::CODE,
        }
    }

    fn of(code: &str) -> Option<Filled> {
        Filled::ALL.into_iter().find(|f| f.code() == code)
    }

    /// The counterparty and the contract of the header.
    fn deal(self) -> (FieldId<Ref<Counterparty>>, FieldId<Ref<Contract>>) {
        match self {
            Filled::Report => {
                let f = ConsignmentReportHeader::F;
                (f.counterparty.any(), f.contract.any())
            }
            Filled::Return => {
                let f = ConsignmentReturnHeader::F;
                (f.counterparty.any(), f.contract.any())
            }
            Filled::ProcessingReturn => {
                let f = ProcessingReturnHeader::F;
                (f.counterparty.any(), f.contract.any())
            }
            Filled::Writeoff => {
                let f = AgentStockWriteoffHeader::F;
                (f.counterparty.any(), f.contract.any())
            }
        }
    }

    /// The name of the goods table.
    fn goods(self) -> &'static str {
        fn name<R>(t: TableId<R, impl Sized>) -> &'static str {
            t.name()
        }
        match self {
            Filled::Report => name(ConsignmentReportTables::F.goods),
            Filled::Return => name(ConsignmentReturnTables::F.goods),
            Filled::ProcessingReturn => name(ProcessingReturnTables::F.goods),
            Filled::Writeoff => name(AgentStockWriteoffTables::F.goods),
        }
    }
}

pub struct GoodsFill;

impl Query for GoodsFill {
    const NAME: &'static str = GOODS_FILL;
    /// A command of the form: needs `EDIT` on the document's type, or `CREATE` for an unsaved
    /// document. A document the body newly refers to needs its own `READ` (checked at the object
    /// stage).
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str = "Рядки документа із залишку запасів у комісіонера (переробника) за договором на дату документа, без запису";
    /// No such contract (1004); not a document of the module, no counterparty or contract (1001).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    /// A form command builds the document and stores nothing, so it is a read; reading the balances
    /// of every item at the agent makes it a computation.
    type Speed = SlowOnLargeData;
    type Input = DocInput;
    type Output = FilledDocument;

    fn execute(&self, input: DocInput, ctx: &ReadCtx<'_>) -> Result<FilledDocument> {
        input.run_read(|mut doc| {
            let Some(filled) = Filled::of(&doc.doc_type) else {
                return Err(Error::field(
                    "doc.type",
                    "Залишком у контрагента заповнюються лише звіт комісіонера, повернення й списання запасів у контрагента",
                ));
            };
            let (cp_field, contract_field) = filled.deal();
            let (Some(cp), Some(contract)) = (
                doc.header.read(cp_field)?,
                doc.header.read(contract_field)?,
            ) else {
                return Err(Error::field(
                    format!("doc.header.{}", contract_field.name()),
                    "Вкажіть контрагента й договір: залишок береться за договором",
                ));
            };
            let c = ctx.catalog_item_of(Contract::CODE, &contract.id())?;
            let agent = Agent::of_contract(ctx, cp, &c, doc.date)?;
            let at = MomentBound::Before(engine::stock::stock_moment(&doc));
            let rows: Vec<Row> = agent_items(ctx, &doc.org, &agent, at)?
                .into_iter()
                .map(|i| {
                    let mut row = Row::new();
                    row.write(G.item, i.item);
                    row.write(G.qty, i.qty);
                    row
                })
                .collect();
            *doc.rows_mut(filled.goods()) = rows;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc).map(FilledDocument)
        })
    }
}
