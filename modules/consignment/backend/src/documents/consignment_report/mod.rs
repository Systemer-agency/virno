//! «Звіт комісіонера» (`consignment.report`): the commission agent's report about the goods it sold
//! (ЦКУ ст. 1022 ч. 1), registered in the committent's books on the date of the sale (НП(С)БО 15
//! п. 8: the income is recognized when the risks pass to the buyer).
//!
//! * Дт 361 Кт 702: the proceeds with VAT; Дт 702 Кт 643: the VAT on the proceeds, already
//!   recognized by the tax invoice of the transfer (the report is no first event);
//! * Дт 902 Кт 283: the cost of the layers at the agent by the method of the policy
//!   (`Valuation::Issue`);
//! * Дт 681 Кт 361: the offset of the agent's advance (`settlements::offset_advance`);
//! * Дт 93 Кт 631 and Дт 644 Кт 631: the agent's fee (ЦКУ ст. 1013; Інструкція № 291 рах. 93:
//!   «комісійні продавцям»); Дт 631 Кт 361: the fee withheld from the proceeds (ЦКУ ст. 1020,
//!   `settlements::net`), not more than the agent's debt;
//! * a sale at a price other than the price of the transfer changes the compensation of that supply
//!   (ЦКУ ст. 1014 ч. 2, 1017 ч. 3; п. 192.1 ПКУ): `vat_events` of an increase (`PRICE_INCREASE` of
//!   the transfer) or a decrease (`RETURN`) for the calculation of adjustment of the tax invoice of
//!   the transfer;
//! * a sale below the purchase price (for a product, the ordinary price) increases the excess over
//!   the base that the transfer booked (п. 188.1, 189.4 ПКУ): the report books the increase as Dt
//!   949 Ct 641 and the event `MIN_BASE` of its own tax invoice of type 15
//!   (`crate::documents::min_base::sold_below`);
//! * the fee is a supply of services by the agent (пп. 14.1.185 ПКУ): `vat_events` IN SHIPMENT and
//!   the rows of the incoming tax invoice «на підставі» the report (`Cap::VatInput`, п. 198.1,
//!   198.6 ПКУ).

mod posting;

/// Print forms of the document.
pub mod print {
    pub mod consignment_report;
}

use engine::accounting::registers::vat_events::VatEventRecord;
use engine::document::BasedOnCheck;
use engine::kinds::{Contract, Counterparty, ExpenseItem, Item};
use engine::prelude::*;
use engine::settlements::register::SettlementRecord;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldSet, FromBasis, Kind, Ref,
    Remainder, Taken, TypedRow,
};
use engine::vat::VatRate;
use engine::vat::input::VatInput;
use kernel::Percent;

use super::codes::{ConsignmentReport, ConsignmentTransfer};
use super::common::{
    DealDraft, GoodsItem, InputVatRow, PricedAmounts, Prices, check_agent, check_goods,
    prices_of_doc, recalc_priced, service_item,
};
use crate::model::AgentKind;
use crate::registers::AgentStockRecord;

engine::typed_document!(
    ConsignmentReport => header = ConsignmentReportHeader, tables = ConsignmentReportTables, totals = ConsignmentReportTotals
);

/// The service of the fee: services only.
fn fee_service(f: FieldMeta) -> FieldMeta {
    service_item(
        f,
        "«{value}» — не послуга: оберіть послугу комісійної винагороди",
    )
}

/// The header of «Звіт комісіонера».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ConsignmentReportHeader {
    /// The commission agent, the deal party; filled from the contract while blank.
    #[field(
        label = "Комісіонер",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        party(role = crate::model::roles::COMMISSION_AGENT, settles)
    )]
    pub counterparty: Ref<Counterparty>,
    #[field(
        label = "Договір",
        ctor = crate::documents::common::contract_of(Self::F.counterparty.name(), &[AgentKind::Commission])
    )]
    pub contract: Ref<Contract>,
    #[field(label = "Номер звіту комісіонера")]
    pub agent_report_number: Option<String>,
    #[field(label = "Дата звіту комісіонера")]
    pub agent_report_date: Option<Date>,
    #[field(label = "Звітний період з")]
    pub period_from: Option<Date>,
    #[field(label = "Звітний період по")]
    pub period_to: Option<Date>,
    /// The fee of the agent, % of the proceeds (ЦКУ ст. 1013 ч. 1).
    #[field(
        label = "Винагорода, %",
        ctor = decimal,
        hint = "Типово — з договору комісії (ЦКУ ст. 1013 ч. 1)",
        derived(crate::documents::derived::FEE_PERCENT, &["contract"])
    )]
    pub fee_percent: Option<Percent>,
    /// The fee with VAT.
    #[field(
        label = "Сума винагороди (з ПДВ)",
        default,
        hint = "Сума продажу × % винагороди; позначте «Сума винагороди вручну», щоб змінити"
    )]
    pub fee_amount: Amount,
    /// The fee is entered by hand (not `total × feePercent`).
    #[field(label = "Сума винагороди вручну", default_value(json!(false)))]
    pub fee_manual: bool,
    /// The service «Комісійна винагорода» (the row of the incoming tax invoice).
    #[field(
        label = "Послуга «Комісійна винагорода»",
        meta = fee_service,
        hint = "Рядок вхідної податкової накладної комісіонера на винагороду"
    )]
    pub fee_service: Option<Ref<Item>>,
    /// The expense item of the fee (рах. 93).
    #[field(
        label = "Стаття витрат",
        hint = "Типово — «Комісійна винагорода» (рахунок 93)",
        derived(crate::documents::derived::FEE_EXPENSE_ITEM, &["date"])
    )]
    pub expense_item: Option<Ref<ExpenseItem>>,
    /// The agent withholds the fee from the proceeds (ЦКУ ст. 1020).
    #[field(
        label = "Утримати винагороду з виручки",
        derived(crate::documents::derived::WITHHOLD_FEE, &["contract"]),
        hint = "ЦКУ ст. 1020: комісіонер утримує належну йому винагороду з коштів, що надійшли для комітента"
    )]
    pub withhold_fee: bool,
}

/// A row of goods that the agent sold, at the sale price.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ReportLine {
    #[field(flatten)]
    pub goods: GoodsItem,
    #[field(
        label = "Ціна продажу",
        hint = "Фактична ціна продажу комісіонером; з ПДВ чи без — за полем договору «Ціни»"
    )]
    pub price: Option<Price>,
    #[field(flatten)]
    pub amounts: PricedAmounts,
}
super::common::priced_row!(ReportLine);
super::common::goods_line_draft!(ReportLineDraft);

/// The tables of «Звіт комісіонера».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct ConsignmentReportTables {
    #[table(label = "Товари")]
    pub goods: Vec<ReportLine>,
}

/// The totals of «Звіт комісіонера».
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct ConsignmentReportTotals {
    #[field(label = "Виручка", default)]
    pub total: Amount,
    #[field(label = "ПДВ", default)]
    pub vat: Amount,
    #[field(label = "Винагорода комісіонера", default)]
    pub fee: Amount,
    #[field(label = "До перерахування комітенту", default)]
    pub to_pay: Amount,
}

/// «Звіт комісіонера».
pub struct ConsignmentReportType;

impl DocumentType for ConsignmentReportType {
    fn meta(&self) -> DocumentTypeMeta {
        let f = ConsignmentReportHeader::F;
        DocumentTypeMeta::of(
            ConsignmentReport::CODE,
            "Звіт комісіонера",
            "Звіти комісіонерів")
        .moves(&[
            AgentStockRecord::CODE,
            SettlementRecord::CODE,
            VatEventRecord::CODE,
        ])
        .capability(Cap::VatInput)
        // The income book of an entrepreneur takes the whole proceeds by it.
        .capability(Cap::AgentSale)
        // The goods sold are the organization's: the rate of the lines follows its status.
        .number_prefix("ЗК-")
        .printable()
        .based_on_type::<ConsignmentTransfer>()
        // The transfer only fills the rows: the goods at the commission agent form one pool per
        // contract, so a document may take goods of an earlier transfer. Stock control rejects
        // taking more than is there on the document's date.
        .base_date(BaseDate::may_precede("the transfer only fills the rows: the goods at the commission agent are kept by the counterparty and the contract, not by the transfer, and the stock control refuses more than is there on the date"))
        // The transfer only fills the agent, the contract and the goods; the stock at the agent and
        // the settlements are kept by the counterparty and contract of the report.
        .base_side_none("the transfer only fills the commission agent, the contract and the goods; the stock at the agent and the settlements are booked by the counterparty and the contract of the report")
        // The transfer only fills the agent and the goods: the report settles the balance of the
        // commission contract.
        .capability(engine::Cap::Basis(engine::caps::BasisDeal::Fills))
        .header_of::<ConsignmentReportHeader>()
        // Semantic groups; the agent and the contract are the report itself.
        .facet(
            "Підстава",
            &[f.agent_report_number.name(), f.agent_report_date.name()],
        )
        .facet("Строки", &[f.period_from.name(), f.period_to.name()])
        .facet(
            "Сума",
            &[
                f.fee_percent.name(),
                f.fee_amount.name(),
                f.fee_manual.name(),
                f.withhold_fee.name(),
            ],
        )
        .facet("Облік", &[f.fee_service.name(), f.expense_item.name()])
        .command(
            DocumentCommand::new(
                crate::usecases::GOODS_FILL,
                "Заповнити залишком у контрагента",
            )
            .hint("Рядки — залишок запасів у контрагента за договором на дату документа")
            .needs(&[f.counterparty.name(), f.contract.name()]),
        )
        .tables_of::<ConsignmentReportTables>()
        .totals_of::<ConsignmentReportTotals>()
    }

    /// «На підставі» a transfer: the goods still at the agent under the contract at the prices
    /// of the transfer.
    fn based_on_check(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        src: &Document,
    ) -> Result<BasedOnCheck> {
        Ok(if src.is_posted() {
            BasedOnCheck::available()
        } else {
            BasedOnCheck::available()
                .needs_post()
                .reason("Звіт комісіонера складається за проведеною передачею на комісію")
        })
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = ConsignmentReportHeader::F;
        let prices = prices_of_doc(ctx, doc, f.contract)?;
        let (total, vat) = recalc_priced(
            ctx,
            doc,
            prices,
            ConsignmentReportTables::F.goods,
            ReportLine::F.price,
        )?;
        // The fee, its withholding and its expense item are derived fields (`documents::derived`).
        // A blank `fee_manual` flag means no, so the fee is calculated.
        if !doc.header.read_or_default(f.fee_manual)? {
            // saturate: a blank percent of a draft is none
            let percent = doc.header.read(f.fee_percent)?.unwrap_or_default();
            doc.header
                .write(f.fee_amount, posting::fee_of(total, percent));
        }
        // saturate: a blank field of a draft counts as zero, as in the form and in the
        // recalculation
        let fee = doc.header.read(f.fee_amount)?.unwrap_or_default();
        // A blank flag means no.
        let to_pay = if doc.header.read_or_default(f.withhold_fee)? {
            total - fee
        } else {
            total
        };
        let t = ConsignmentReportTotals::F;
        doc.totals.write(t.total, total);
        doc.totals.write(t.vat, vat);
        doc.totals.write(t.fee, fee);
        doc.totals.write(t.to_pay, to_pay);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        posting::post(ctx, doc)
    }
}

/// The input VAT rows of a report for the engine (`app.vat_input_rows`): [`fee_input_vat`].
fn input_vat(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<VatInput> {
    let f = ConsignmentReportHeader::F;
    fee_input_vat(
        ctx,
        &engine::vat::VatRates::on(ctx, doc.date)?,
        // saturate: a blank field of a draft counts as zero, as in the form and in the
        // recalculation
        doc.header.read(f.fee_amount)?.unwrap_or_default(),
        doc.header.read(f.fee_service)?,
    )
}

/// The rate of the fee's service: the card's rate by the shared rule of the core
/// ([`engine::vat::item_rate`]), or, if no service is named, the basic rate of `rates` (пп. «а»
/// п. 193.1 ПКУ).
pub(super) fn fee_rate(
    ctx: &dyn engine::BoundedReads,
    rates: &engine::vat::VatRates,
    service: Option<Ref<Item>>,
) -> Result<VatRate> {
    match service {
        Some(s) => engine::vat::item_rate_of(ctx, s, rates),
        None => rates.standard(),
    }
}

/// The input VAT of a report: the fee of the agent, one row of the service «Комісійна
/// винагорода» (пп. 14.1.185, п. 198.1, 198.6 ПКУ).
pub(super) fn fee_input_vat(
    ctx: &dyn engine::BoundedReads,
    rates: &engine::vat::VatRates,
    fee: Amount,
    service: Option<Ref<Item>>,
) -> Result<VatInput> {
    let rate = Some(fee_rate(ctx, rates, service)?);
    let vat = Prices::vat_in(rates, fee, rate);
    let net = fee - vat;
    let input = InputVatRow {
        item: service,
        qty: Qty::from_int(1),
        price: Price::new(net.decimal()),
        amount: net,
        vat_rate: rate,
        vat_amount: vat,
    };
    let mut row = Row::new();
    input.write(&mut row);
    Ok(VatInput {
        rows: vec![row],
        gross: fee,
        vat,
    })
}

/// Registers the document type with its print form and the rows of its input VAT.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(ConsignmentReportType)
        .print(print::consignment_report::ConsignmentReportForm)
        .typed::<ConsignmentReport>()
        .supply_lines(&[engine::vat::supply::SellerCap::Sells])
        .invariants()
        .based_on::<ConsignmentTransfer>()
        // The report of a commission agent (the sale to the customer, 361 / 681 under the contract
        // of commission) moves the settlements of the core.
        .legal_paths(engine::settlements::register::RULES);
    // The rows of the supplier's tax invoice that carry its input VAT (`engine::vat::input`). By
    // the capability `VAT_INPUT` the document is also a legal operation of the rule of mod-vat
    // (D06): the fee of an agent or a processor who is not a VAT payer gives no input VAT (п. 198.6
    // ПКУ).
    let rows: engine::vat::input::InputRows = input_vat;
    m.contribute::<engine::vat::input::VatInputRows>(
        engine::app::ByDocType::of::<ConsignmentReport>(rows),
    );
}

/// Invariants of a report on its structure (`engine::typed::DocInvariants`): the agent's commission
/// contract, the goods, a fee within the revenue, the period of the report. The document is read as
/// a draft, so these errors come together with the generic ones.
impl DocInvariants for ConsignmentReport {
    type Reading = DocDraft<ConsignmentReport>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let f = ConsignmentReportHeader::F;
        let deal = DealDraft {
            contract: doc.header.contract,
            counterparty: doc.header.counterparty,
        };
        let kinds = [AgentKind::Commission];
        check_agent(ctx, doc.doc.date, deal, f.contract, &kinds, errors)?;
        check_goods(
            ctx,
            (&doc.doc.org, doc.doc.date),
            ConsignmentReportTables::F.goods,
            &doc.tables.goods,
            Some(AgentKind::Commission),
            errors,
        )?;
        // saturate: a blank amount is zero (the lenient reading of numbers)
        let total = doc.totals.total.unwrap_or(Amount::ZERO);
        // saturate: a blank amount is zero (the lenient reading of numbers)
        let fee = doc.header.fee_amount.unwrap_or(Amount::ZERO);
        if fee.is_negative() || fee > total {
            errors.push(
                f.fee_amount
                    .error("Винагорода не може бути від'ємною або більшою за виручку"),
            );
        }
        let (from, to) = (doc.header.period_from, doc.header.period_to);
        if let (Some(from), Some(to)) = (from, to)
            && from > to
        {
            errors.push(
                f.period_to
                    .error("Кінець звітного періоду раніше за його початок"),
            );
        }
        if to.is_some_and(|t| t > doc.doc.date) {
            errors.push(f.period_to.error(
                "Звітний період комісіонера не може закінчуватися пізніше за дату документа: дохід визнається на дату продажу (НП(С)БО 15 п. 8)",
            ));
        }
        Ok(())
    }
}

/// «Звіт комісіонера» на підставі «Передачі на комісію»: the agent, the contract and the goods of
/// the transfer (with the price of the transfer until the agent gives the price of the sale).
impl FromBasis<ConsignmentTransfer> for ConsignmentReport {
    fn from_basis(
        basis: &DocDraft<ConsignmentTransfer>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let f = ConsignmentReportHeader::F;
        super::consignment_transfer::copy_deal(basis, doc, f.counterparty, f.contract);
        // What is left at the agent: the transfer minus what the agent's posted reports and returns
        // on it have taken.
        let left = taken
            .rest(|took| super::consignment_transfer::goods_left(ctx, basis, doc.date, took))?;
        super::consignment_transfer::copy_goods_left(
            basis,
            left.get(),
            doc,
            ConsignmentReportTables::F.goods,
            ReportLine::F.price,
        );
        Ok(left.map(|_| ()))
    }
}

/// The document's supply lines for its tax invoice (`engine::vat::supply`): the goods the agent
/// sold.
impl engine::vat::supply::SupplyLines for ConsignmentReport {
    fn supply_lines(
        ctx: &dyn engine::BoundedReads,
        doc: &engine::document::Document,
    ) -> engine::error::Result<Vec<engine::vat::supply::SupplyLine>> {
        engine::vat::supply::item_lines(ctx, doc, &[])
    }
}
