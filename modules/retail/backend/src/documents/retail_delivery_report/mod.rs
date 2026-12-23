//! «Звіт служби доставки» (`retail.delivery_report`, a provisional decision): the parcels that a
//! delivery service handed to the buyers on the report date, and the cash on delivery it collected.
//! The revenue is recognized when the goods are handed to the buyer (П(С)БО 15 п. 8: until then the
//! buyer may refuse the goods and the risks are ours; ЦКУ ст. 664 ч. 1 п. 1 — the obligation to
//! deliver is performed at the handover; one variant of an open question):
//!
//! | Dt | Ct | amount |
//! |---|---|---|
//! | 361 [покупець, договір] | 702 [товар] (the revenue account of the item) | the price with VAT |
//! | 702 [товар] | 643 [покупець, договір] | the VAT booked on 643 by the handover (the first event, `retail.delivery_handover`); the rest goes to Кт 641 |
//! | 902 [товар] | 281 [товар, склад служби доставки] | the cost of the goods (the costing provider) |
//! | 681 | 361 | offset of the buyer's advance |
//! | 377 [служба, договір] (`policy.retail.paymentAgentAccount`) | 361 [покупець, договір] | the cash on delivery collected by the service, a claim on it; the event `AGENT_HELD` (no first event) |
//!
//! The service's transfer to the bank account is «Надходження від платіжного агента»
//! (`retail.agent_settlement`): the shipment was the first event, so there is no new tax invoice.

/// Print forms of the document.
pub mod print {
    pub mod retail_delivery_report_form;
}

use std::collections::BTreeMap;

use engine::acc;
use engine::kinds::{Contract, Counterparty, Item};
use engine::links::Executes;
use engine::prelude::*;
use engine::settlements::{
    SettlementAccounts, SettlementMove, Side, advance_offset_in, offset_advance_valued,
};
use engine::stock::{GlSide, StockAccounts, StockPlace, Valuation, ValueExt, item_accounts};
use engine::typed::{
    AnyDocRef, DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldSet, Kind, Link, Ref,
    TableSet, TypedRow,
};

use super::common::{path, row_msg};
use super::retail_agent_payment::{AGENT_CONTRACTS, HeldPayment, agent_side, post_held};
use super::retail_delivery_handover::{
    HandoverHeader, RETAIL_DELIVERY_HANDOVER, RetailDeliveryHandover, goods_lines,
};
use crate::model::policy::RetailPolicy;

engine::document_kind!(
    /// «Звіт служби доставки».
    pub RetailDeliveryReport = "retail.delivery_report"
);
engine::typed_document!(
    RetailDeliveryReport => header = DeliveryReportHeader, tables = DeliveryReportTables, totals = DeliveryReportTotals
);

/// Code of the document type.
pub const RETAIL_DELIVERY_REPORT: &str = RetailDeliveryReport::CODE;

const PARCELS_LABEL: &str = "Вручені відправлення";

/// The header: the delivery service and the contract with it.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DeliveryReportHeader {
    #[field(
        label = "Служба доставки",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.delivery_service_contract.name()),
        party(role = crate::model::roles::CARRIER, extra)
    )]
    pub delivery_service: Ref<Counterparty>,
    #[field(
        label = "Договір зі службою доставки",
        ctor = engine::core_catalogs::contract_ref(Self::F.delivery_service.name(), AGENT_CONTRACTS)
    )]
    pub delivery_service_contract: Ref<Contract>,
}

/// A parcel handed to the buyer.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DeliveredParcel {
    #[field(
        label = "Передача службі доставки",
        meta = super::retail_delivery_handover::handover_choices
    )]
    pub handover: Link<Executes, RetailDeliveryHandover>,
    #[field(
        label = "Отримано накладеним платежем",
        hint = "Сума, яку служба прийняла від покупця; типово — сума відправлення",
        derived(crate::documents::derived::COLLECTED, &["handover"])
    )]
    pub collected: Option<Amount>,
    #[field(label = "Сума з ПДВ", read_only, default)]
    pub total: Amount,
}

/// The tables: the parcels.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct DeliveryReportTables {
    #[table(label = PARCELS_LABEL)]
    pub parcels: Vec<DeliveredParcel>,
}

/// The totals (`fill`).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct DeliveryReportTotals {
    #[field(no_meta)]
    pub collected: Option<Amount>,
    #[field(no_meta)]
    pub total: Option<Amount>,
}

/// The posted handover of a parcel (an error on its row otherwise).
pub(crate) fn posted_handover(
    ctx: &dyn PostingReads,
    handover: impl Into<Id>,
) -> Result<Option<Document>> {
    Ok(ctx
        .document_opt(&handover.into())?
        .filter(|d| d.doc_type == RETAIL_DELIVERY_HANDOVER && d.is_posted() && !d.deletion_mark))
}

/// The total with VAT of a handover.
pub(crate) fn handover_total(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Amount> {
    Ok(goods_lines(ctx, doc)?.iter().map(|l| l.gross).sum())
}

/// The documents (other than `except`) that have already taken a handover: posted parcel reports
/// and returns. A parcel is handed to the buyer or returned once.
pub(crate) fn taken_by(
    ctx: &dyn PostingReads,
    org: &Id,
    handover: &AnyDocRef,
    except: &AnyDocRef,
) -> Result<Option<Document>> {
    let returned = super::retail_delivery_return::DeliveryReturnHeader::F.handover;
    for (ty, table, (field, label)) in [
        (
            RETAIL_DELIVERY_REPORT,
            DeliveryReportTables::F.parcels.name(),
            (
                DeliveredParcel::F.handover.name(),
                DeliveredParcel::F.handover.label(),
            ),
        ),
        (
            super::retail_delivery_return::RETAIL_DELIVERY_RETURN,
            "",
            (returned.name(), returned.label()),
        ),
    ] {
        let f = DocFilter {
            org: Some(*org),
            types: Some(vec![ty.into()]),
            status: Some(DocStatus::Posted),
            include_deleted: Some(false),
            ..Default::default()
        };
        for d in ctx.all_documents(&f)? {
            if d.id == except.id() || d.deletion_mark {
                continue;
            }
            let id = handover.id().to_string();
            let takes = if table.is_empty() {
                d.header.text_of(field, label)? == id
            } else {
                let mut takes = false;
                for r in d.rows(table) {
                    takes = takes || r.text_of(field, label)? == id;
                }
                takes
            };
            if takes {
                return Ok(Some(d));
            }
        }
    }
    Ok(None)
}

pub struct RetailDeliveryReportType;

impl DocumentType for RetailDeliveryReportType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            RETAIL_DELIVERY_REPORT,
            "Звіт служби доставки",
            "Звіти служби доставки",
        )
        .total_labels(&[
            ("collected", "Отримано накладеним платежем"),
            engine::meta::total_labels::TOTAL,
        ])
        .moves(&[
            engine::stock::register::StockRecord::CODE,
            engine::settlements::REGISTER,
            engine::vat::VAT_EVENTS,
        ])
        .number_prefix("ЗСД-")
        .printable()
        .header_of::<DeliveryReportHeader>()
        .tables_of::<DeliveryReportTables>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = DeliveredParcel::F;
        let table = DeliveryReportTables::F.parcels.name();
        let (mut collected, mut total) = (Amount::ZERO, Amount::ZERO);
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let rows = doc.table_draft(DeliveryReportTables::F.parcels).value;
        for (i, r) in rows.iter().enumerate() {
            let Some(h) = r.handover else { continue };
            let Some(hd) = ctx.document_opt(&h.id())? else {
                continue;
            };
            let sum = handover_total(ctx, &hd)?;
            // saturate: a blank value reads as its default; the document invariants reject fields
            // that must not be blank
            let got = r.collected.unwrap_or(sum);
            if let Some(row) = doc.rows_mut(table).get_mut(i) {
                row.write(f.total, sum);
                // «Отримано» is a derived field: the amount of the parcel (`documents::derived`)
            }
            collected += got;
            total += sum;
        }
        let t = DeliveryReportTotals::F;
        doc.totals.write(t.collected, collected);
        doc.totals.write(t.total, total);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = DeliveryReportHeader::read(&doc.header)?;
        let parcels = DeliveryReportTables::read(&doc.tables)?.parcels;
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        let agent_account = policy.payment_agent_account();
        let agent = agent_side(
            ctx,
            agent_account,
            h.delivery_service,
            h.delivery_service_contract,
        )?;
        let accounts = SettlementAccounts::for_org(ctx, &doc.org, doc.date)?;
        let stock = StockAccounts::for_posting(ctx)?;
        let chart = ctx.chart()?;
        let acc_policy = ctx.policy()?;
        let payer = ctx.is_vat_payer(&doc.org, doc.date)?;
        let tax = engine::vat::liability::vat_tax_id(ctx)?;
        let mut set = MovementSet::new();
        // (buyer, contract) → the revenue (amount, VAT) the document accrues
        let mut accrued: BTreeMap<(Id, Id), (Amount, Amount)> = BTreeMap::new();
        // (buyer, contract) → the VAT on 643 the revenue may still close
        let mut on_643: BTreeMap<(Id, Id), Amount> = BTreeMap::new();
        let consignment =
            engine::vat::balance_kind::kind_ref(ctx, engine::vat::Kind643::Consignment)?.id();
        let mut held: Vec<HeldPayment> = Vec::new();
        let mut line = 0i64;
        for p in &parcels {
            let hd = posted_handover(ctx, p.handover)?.ok_or_else(|| {
                Error::business(format!(
                    "Передачу службі доставки {} не проведено",
                    p.handover
                ))
            })?;
            let hh = HandoverHeader::read(&hd.header)?;
            let (cp, contract) = (hh.counterparty.id(), hh.contract.id());
            let subs = [Some(cp.to_string()), Some(contract.to_string()), None];
            let party = engine::settlements::foreign_accounts(ctx, &cp)?;
            let receivable =
                engine::typed::Account::parse(accounts.debt(Side::Customer, party), &chart)?;
            let what = format!(
                "вручено покупцеві за експрес-накладною {}, {}",
                // saturate: a blank value reads as its default; the document invariants reject fields
                // that must not be blank
                hh.tracking_number.clone().unwrap_or_default(),
                doc.number
            );
            let open_643 = match on_643.get(&(cp, contract)) {
                Some(v) => *v,
                None => {
                    let q = AccountQuery::new(acc::TAX_LIABILITIES.code())
                        .sub(0, cp)
                        .sub(1, contract)
                        .sub(2, consignment);
                    ctx.account_balance(&q)?
                        .iter()
                        .map(|r| r.net())
                        .sum::<Amount>()
                        .max_of(Amount::ZERO)
                }
            };
            let mut open_643 = open_643;
            let (mut gross_total, mut vat_total) = (Amount::ZERO, Amount::ZERO);
            for l in goods_lines(ctx, &hd)? {
                line += 1;
                let item = ctx.catalog_item_of(Item::CODE, &l.item.id())?;
                let ia = item_accounts(&item, &acc_policy)?;
                let mut revenue = GlEntry::between(
                    receivable.clone(),
                    engine::typed::Account::clone(&ia.revenue),
                    l.gross,
                )
                .cr_by_kind(&chart, [(Item::CODE, l.item.id())])
                .content(format!("Дохід від реалізації: {what}"))
                .line(line);
                revenue.dr_sub = subs.clone();
                set.entry(revenue);
                if payer && !l.vat.is_zero() {
                    // The VAT the handover booked ahead of the revenue (Дт 643) is closed by it,
                    // the rest is the liability of the date.
                    let covered = l.vat.min_of(open_643);
                    open_643 -= covered;
                    let mut e = GlEntry::between(
                        engine::typed::Account::clone(&ia.revenue),
                        acc::TAX_LIABILITIES.account(),
                        l.vat,
                    )
                    .dr_by_kind(&chart, [(Item::CODE, l.item.id())])
                    .content(format!("Податкові зобов'язання з ПДВ у виручці: {what}"))
                    .line(line);
                    // Sets the kind that the handover booked, «Товари в комісіонера».
                    e.cr_sub = [
                        Some(cp.to_string()),
                        Some(contract.to_string()),
                        Some(consignment.to_string()),
                    ];
                    for e in engine::vat::liability::supply(e, covered, tax.as_deref()) {
                        set.entry(e);
                    }
                }
                let account = stock.of(ctx, &l.item.id())?;
                set.value(
                    &chart,
                    Valuation::Issue {
                        from: StockPlace::stock(hh.delivery_warehouse.id(), &account),
                        item: l.item.id(),
                        qty: l.qty,
                        dr: GlSide::new(&ia.cost).sub(Item::CODE, l.item.id()),
                        content: format!("Собівартість реалізованих товарів: {what}"),
                        line,
                    },
                );
                gross_total += l.gross;
                vat_total += l.vat;
            }
            on_643.insert((cp, contract), open_643);
            // The advance of the buyer covers the revenue first (Інструкція № 291, субрах. 681).
            let balance = engine::settlements::balance(
                ctx,
                engine::typed::Ref::new(cp),
                engine::typed::Ref::new(contract),
                Side::Customer,
            )?;
            let deal = engine::settlements::deal::deal_of(
                ctx,
                cp,
                &ctx.catalog_item_of(Contract::CODE, &contract)?,
            )?;
            let offset = advance_offset_in(balance, kernel::CurAmount::uah(gross_total))?;
            if let Some(e) = offset_advance_valued(
                Side::Customer,
                &accounts,
                &deal,
                offset,
                format!("Залік авансу покупця, {}", doc.number),
            ) {
                set.entry(e);
            }
            set.movement(
                SettlementMove::new(Side::Customer, cp, contract)
                    .sign(1)
                    .valued(kernel::Valued::in_uah(gross_total))
                    .vat(vat_total)
                    .movement(),
            );
            let e = accrued.entry((cp, contract)).or_default();
            // What the advance offset is settled already: the cash on delivery settles the rest.
            e.0 += gross_total - offset.uah();
            e.1 += vat_total;
            // saturate: a blank value reads as its default; the document invariants reject fields
            // that must not be blank
            let collected = p.collected.unwrap_or(gross_total);
            if collected.is_positive() {
                held.push(HeldPayment {
                    counterparty: hh.counterparty,
                    contract: hh.contract,
                    amount: collected,
                    content: format!("накладений платіж, {what}"),
                });
            }
        }
        post_held(
            ctx,
            doc,
            (agent_account, agent),
            &held,
            &accrued,
            false,
            &mut set,
        )?;
        Ok(set)
    }
}

/// The invariants: the parcels are posted handovers of the same delivery service, each handed over
/// or returned once; the cash collected does not exceed the parcel price.
impl DocInvariants for RetailDeliveryReport {
    type Reading = DocDraft<RetailDeliveryReport>;

    fn check_reads(
        draft: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        draft.strict_problems()?;
        let doc = &draft.doc;
        let table = DeliveryReportTables::F.parcels.name();
        let f = DeliveredParcel::F;
        if draft.tables.parcels.is_empty() {
            errors.push(FieldError::new(table, "Додайте вручені відправлення"));
        }
        let mut seen: Vec<Link<Executes, RetailDeliveryHandover>> = Vec::new();
        for (i, p) in draft.tables.parcels.iter().enumerate() {
            let Some(h) = p.handover else { continue };
            let at = path(table, i, f.handover);
            let msg = |m: &str| row_msg(PARCELS_LABEL, i, m);
            if seen.contains(&h) {
                errors.push(FieldError::new(at, msg("відправлення вже є у звіті")));
                continue;
            }
            seen.push(h);
            let Some(hd) = posted_handover(ctx, h)? else {
                errors.push(FieldError::new(
                    at,
                    msg("передачу службі доставки не проведено"),
                ));
                continue;
            };
            if hd.date > doc.date {
                errors.push(FieldError::new(
                    at,
                    msg("передача службі доставки пізніша за дату звіту"),
                ));
                continue;
            }
            // saturate(input): `check_reads` reads a form, a card or a draft before it is saved;
            // the generic check on save reports a malformed field
            let hh = HandoverHeader::read_draft(&hd.header).value;
            if hh.delivery_service != draft.header.delivery_service {
                errors.push(FieldError::new(
                    at,
                    msg("відправлення передано іншій службі доставки"),
                ));
                continue;
            }
            if let Some(other) = taken_by(ctx, &doc.org, &AnyDocRef(h.id()), &AnyDocRef(doc.id))? {
                errors.push(FieldError::new(
                    at,
                    msg(&format!(
                        "відправлення вже внесено в «{}»",
                        ctx.document_title(&other.id)?
                            .unwrap_or_else(|| other.number.clone())
                    )),
                ));
                continue;
            }
            let total = handover_total(ctx, &hd)?;
            // saturate: a blank value reads as its default; the document invariants reject fields
            // that must not be blank
            let collected = p.collected.unwrap_or(total);
            if collected.is_negative() || collected > total {
                errors.push(FieldError::new(
                    path(table, i, f.collected),
                    msg(&format!(
                        "отримана сума має бути від 0 до суми відправлення {}",
                        kernel::format_amount_ua(total)
                    )),
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    use engine::stock::MovesStock;
    m.document(RetailDeliveryReportType)
        .place(crate::model::MODULE, 86)
        .moves_stock()
        // The revenue and the cash on delivery settle the buyers.
        .legal_paths(engine::settlements::register::RULES)
        .typed::<RetailDeliveryReport>()
        .invariants();
}

/// Registers the print forms of the document.
pub(super) fn register_print_forms(m: &mut ModuleBuilder<'_>) {
    m.print_form(print::retail_delivery_report_form::DeliveryReportForm);
}
