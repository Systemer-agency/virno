//! The tax invoice of type 14 of the recipient of a nonresident's services (п. 208.2 ПКУ). It is
//! drawn up «на підставі» a purchase of the services or a payment to the nonresident, on the
//! increase of the first event of the contract, with the tax credit on its registration in ЄРПН.

use engine::acc;
use engine::cash::DealView;
use engine::core_catalogs::{Item, ItemData};
use engine::kinds::{Contract, Counterparty};
use engine::prelude::*;
use engine::typed::{AnyDocRef, CapSource, Kind, Ref, TypedRow};
use engine::vat::VatRate;
use kernel::{CurAmount, Exact, KernelError, NetAmount, Rounding};

use super::TaxInvoiceHeader;
use crate::invoices::documents::TAX_INVOICE;
use crate::invoices::documents::common::{
    contract_currency_of, contract_key, fx_rate, invoice_content, register_sums, vat_tax_ref,
};
use crate::invoices::documents::rows::{self, InvoiceQty, InvoiceRow, ROWS};
use crate::invoices::documents::tax_invoice::is_reverse_charge;
use crate::invoices::registers::erpn;
use crate::model::codes::FirstEvent;
use crate::model::rates::ua_date;
use crate::model::reasons::ReasonType;
use crate::model::sources::{REVERSE_CHARGE, is_purchase};
use crate::registers::vat_invoices::{
    self as register, InvoiceBasis, InvoiceDirection, InvoiceKind, InvoiceMovement,
};

/// The rows of a purchase from a nonresident with an item:
/// `(item, qty, net amount in the contract currency)`, the services and the goods alike
/// ([`rows::is_service`] tells them apart).
fn item_rows_cur(
    ctx: &dyn engine::BoundedReads,
    src: &Document,
) -> Result<Vec<(CatalogItem, Qty, CurAmount)>> {
    // The rows of a purchase (a document of another module) are read by the keys of the generic
    // rows of a supply.
    let currency = contract_currency_of(ctx, src)?;
    let mut out = Vec::new();
    for table in src.tables.values() {
        for r in table {
            let Some(item_id) = r.get_id("item")? else {
                continue;
            };
            let Some(item) = ctx.catalog_item_opt(&item_id)? else {
                continue;
            };
            if item.catalog_type != Item::CODE {
                continue;
            }
            let qty = r.get_qty("qty")?;
            let price = r.get_price("price")?;
            let net_cur = match price * qty {
                a if a.is_positive() => a,
                _ => r.get_amount("amount")?,
            };
            out.push((item, qty, CurAmount::new(net_cur, currency)));
        }
    }
    Ok(out)
}

/// Service rows of a purchase from a nonresident: `(item, qty, net amount in the contract
/// currency)` of the rows whose item is a service.
pub(super) fn service_rows_cur(
    ctx: &dyn engine::BoundedReads,
    src: &Document,
) -> Result<Vec<(CatalogItem, Qty, CurAmount)>> {
    crate::invoices::documents::generator::kept(item_rows_cur(ctx, src)?, |(item, _, _)| {
        rows::is_service(item)
    })
}

/// The goods of a purchase from a nonresident (the rows whose item is not a service), net, in the
/// contract currency. A payment under the same contract settles them first (the first event of the
/// services is the flow of the services).
fn goods_total_cur(ctx: &dyn engine::BoundedReads, src: &Document) -> Result<CurAmount> {
    let mut total = CurAmount::zero(contract_currency_of(ctx, src)?);
    for (item, _, net) in item_rows_cur(ctx, src)? {
        if rows::is_service(&item)? {
            continue;
        }
        total = cur(total.checked_add(cur(net.max_of(CurAmount::zero(net.currency())))?))?;
    }
    Ok(total)
}

/// What a purchase or a payment adds to the flows of a contract with a nonresident, in the
/// contract currency: `(services received, goods received, paid)`.
pub(super) fn reverse_charge_contribution(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<(CurAmount, CurAmount, CurAmount)> {
    let currency = contract_currency_of(ctx, doc)?;
    let zero = CurAmount::zero(currency);
    if is_purchase(ctx.app(), &doc.doc_type) {
        let mut services = zero;
        for (_, _, a) in service_rows_cur(ctx, doc)? {
            services = cur(services.checked_add(cur(a.max_of(zero))?))?;
        }
        Ok((services, goods_total_cur(ctx, doc)?, zero))
    } else {
        // The amount of a money document (of another module) is in the currency of its account,
        // which is the currency of its contract (the validation of `mod-cash`).
        let paid = CurAmount::new(doc.header.get_amount("amount")?, currency);
        Ok((zero, zero, cur(paid.max_of(zero))?))
    }
}

/// Unwraps the arithmetic on the amounts of one contract: they share one currency, so an error here
/// is a defect.
fn cur<T>(r: std::result::Result<T, KernelError>) -> Result<T> {
    r.map_err(|e| Error::internal(e.to_string()))
}

/// The posted documents of the types `types` of the counterparty `cp` and the contract `contract`
/// of `src`, in the order of the books: the documents that moved the settlements of that key, read
/// by the key (the counterparty is the first dimension of the settlements). A source without a
/// counterparty has none: a service of a nonresident always names its supplier.
fn reverse_charge_sources(
    ctx: &dyn engine::BoundedReads,
    src: &Document,
    types: &[String],
    cp: Option<Ref<Counterparty>>,
    contract: Option<Ref<Contract>>,
) -> Result<Vec<Document>> {
    let Some(cp) = cp else {
        return Ok(Vec::new());
    };
    let key = match contract {
        Some(c) => RegKey::of(cp).eq("contract", c),
        None => RegKey::of(cp).is_null("contract"),
    };
    let mut seen: Vec<Id> = Vec::new();
    let mut out: Vec<Document> = Vec::new();
    let h = TaxInvoiceHeader::F;
    for m in ctx.key_movements(engine::settlements::REGISTER, &src.org, &key, None, None)? {
        if seen.contains(&m.recorder_id) {
            continue;
        }
        seen.push(m.recorder_id);
        let Some(d) = ctx.document_opt(&m.recorder_id)? else {
            continue;
        };
        if !types.contains(&d.doc_type) || !d.is_posted() || d.deletion_mark {
            continue;
        }
        // The deal party and the contract by their types (a posted document passed its checks).
        if d.header.read(h.contract)? == contract
            && engine::document::party::deal_party_id(ctx.app(), &d)? == Some(cp.id())
        {
            out.push(d);
        }
    }
    out.sort_by_key(|d| d.moment());
    Ok(out)
}

/// The first event of a contract of services of a nonresident (п. 187.1, 208.2 ПКУ) before and
/// after a source document, in the contract currency: the larger of the services received by posted
/// purchases and the payments **for the services**, that is, the payments to the nonresident less
/// the goods received under the same contract. A payment settles the debt for the goods first;
/// otherwise the payment for imported goods would «cover» a service of the same contract and no tax
/// invoice of type 14 would be offered. The tax invoice of type 14 of the source is drawn up only
/// on the increase `after − before`: a payment for an act already taxed, or an act within a
/// prepayment already taxed, does not raise the liabilities again.
pub fn reverse_charge_cover(
    ctx: &dyn engine::BoundedReads,
    src: &Document,
) -> Result<(CurAmount, CurAmount)> {
    let key = crate::invoices::documents::deal_key(ctx.app(), src)?;
    let (cp, contract) = (key.counterparty, key.contract);
    // The list is never empty, because the source's type is one of them (an empty list would filter
    // no type).
    let mut types = ctx.app().documents_with(REVERSE_CHARGE);
    if !types.contains(&src.doc_type) {
        types.push(src.doc_type.clone());
    }
    let docs = reverse_charge_sources(ctx, src, &types, cp.map(Ref::new), contract.map(Ref::new))?;
    let zero = CurAmount::zero(contract_currency_of(ctx, src)?);
    let (mut s_before, mut g_before, mut p_before) = (zero, zero, zero);
    let (mut s_after, mut g_after, mut p_after) = (zero, zero, zero);
    for d in docs.iter().filter(|d| d.id != src.id) {
        let (s, g, p) = reverse_charge_contribution(ctx, d)?;
        if d.moment() < src.moment() {
            s_before = cur(s_before.checked_add(s))?;
            g_before = cur(g_before.checked_add(g))?;
            p_before = cur(p_before.checked_add(p))?;
        }
        if d.moment() <= src.moment() {
            s_after = cur(s_after.checked_add(s))?;
            g_after = cur(g_after.checked_add(g))?;
            p_after = cur(p_after.checked_add(p))?;
        }
    }
    let (s, g, p) = reverse_charge_contribution(ctx, src)?;
    s_after = cur(s_after.checked_add(s))?;
    g_after = cur(g_after.checked_add(g))?;
    p_after = cur(p_after.checked_add(p))?;
    // The payments for the services: what the goods of the contract leave of the money.
    let for_services = |p: CurAmount, g: CurAmount| -> Result<CurAmount> {
        cur(cur(p.checked_sub(g))?.max_of(zero))
    };
    Ok((
        cur(s_before.max_of(for_services(p_before, g_before)?))?,
        cur(s_after.max_of(for_services(p_after, g_after)?))?,
    ))
}

/// Why no tax invoice of type 14 is drawn up «на підставі» a purchase of services from a
/// nonresident or a payment to it: one is already drawn up on it, or the document does not raise
/// the first event of the contract (п. 187.1, 208.2 ПКУ). `None` if one may be drawn up.
pub fn reverse_charge_refusal(
    ctx: &dyn engine::BoundedReads,
    src: &Document,
) -> Result<Option<String>> {
    // Services supplied outside Ukraine: not an object of VAT (пп. «б» п. 185.1, п. 186.3 ПКУ).
    if crate::invoices::queries::not_object::supplied_abroad(ctx, src)? {
        return Ok(Some(
            crate::invoices::queries::not_object::no_reverse_charge_text(ctx, src)?,
        ));
    }
    let name = ctx.repr(&src.id.to_string())?;
    // The tax invoices made for the source, by the index of the links.
    let existing = crate::invoices::documents::generator::existing_for(
        ctx,
        &src.org,
        TAX_INVOICE,
        &AnyDocRef(src.id),
    )?;
    let mut charged: Vec<&Document> = Vec::new();
    for d in &existing {
        if is_reverse_charge(d)? {
            charged.push(d);
        }
    }
    let existing = charged;
    if !existing.is_empty() {
        let numbers: Vec<&str> = existing.iter().map(|d| d.number.as_str()).collect();
        return Ok(Some(format!(
            "ПН типу 14 на «{name}» уже складено: {}. Друга ПН на ту саму першу подію подвоїла б податкові зобов'язання (п. 187.1, 208.2 ПКУ)",
            numbers.join(", ")
        )));
    }
    let (before, after) = reverse_charge_cover(ctx, src)?;
    if cur(after.checked_cmp(before))? != std::cmp::Ordering::Greater {
        let scope = match contract_key(src)?.contract {
            Some(c) => format!("договором «{}»", ctx.repr(&c.to_string())?),
            None => "постачальником без договору".to_string(),
        };
        // An earlier document of the contract may have raised the first event and have no tax
        // invoice of type 14 yet (a prepayment, then the act: the tax invoice belongs to the
        // payment).
        if let Some(earlier) = untaxed_earlier_source(ctx, src)? {
            let earlier = ctx.repr(&earlier.to_string())?;
            return Ok(Some(format!(
                "Документ «{name}» не збільшує першу подію за {scope}: першою подією послуг нерезидента був документ «{earlier}», на який податкову накладну типу 14 ще не складено — складіть її на підставі «{earlier}» (п. 187.1, 208.2 ПКУ)"
            )));
        }
        return Ok(Some(format!(
            "Документ «{name}» не збільшує першу подію за {scope}: послуги нерезидента вже оподатковано на дату попереднього акта чи оплати (п. 187.1, 208.2 ПКУ), податкова накладна типу 14 не потрібна"
        )));
    }
    Ok(None)
}

/// The latest document of `src`'s contract, before `src`, that raised the first event of the
/// nonresident's services ([`reverse_charge_cover`] of that document grows) and has no tax invoice
/// of type 14 drawn up «на підставі» it. `None` if every raise is taxed.
fn untaxed_earlier_source(ctx: &dyn engine::BoundedReads, src: &Document) -> Result<Option<Id>> {
    let key = crate::invoices::documents::deal_key(ctx.app(), src)?;
    let mut types = ctx.app().documents_with(REVERSE_CHARGE);
    if !types.contains(&src.doc_type) {
        types.push(src.doc_type.clone());
    }
    let h = TaxInvoiceHeader::F;
    // A tax invoice of type 14 of the contract keyed in by hand without a source (on the
    // prepayment) has already taxed the raise, so there is nothing to point to. This reads the
    // posted tax invoices of the contract by the key of `vat.invoices`.
    let keyed =
        crate::invoices::documents::generator::posted_of_contract(ctx, &src.org, key, TAX_INVOICE)?;
    for t in &keyed {
        if is_reverse_charge(t)? && t.header.blank_at(h.source_document) {
            return Ok(None);
        }
    }
    let docs = reverse_charge_sources(
        ctx,
        src,
        &types,
        key.counterparty.map(Ref::new),
        key.contract.map(Ref::new),
    )?;
    let mut found = None;
    for d in docs
        .iter()
        .filter(|d| d.id != src.id && d.moment() < src.moment())
    {
        let (before, after) = reverse_charge_cover(ctx, d)?;
        if cur(after.checked_cmp(before))? != std::cmp::Ordering::Greater {
            continue;
        }
        let invoices = crate::invoices::documents::generator::existing_for(
            ctx,
            &src.org,
            TAX_INVOICE,
            &AnyDocRef(d.id),
        )?;
        let mut charged = false;
        for t in &invoices {
            charged |= is_reverse_charge(t)?;
        }
        if !charged {
            found = Some(d.id);
        }
    }
    Ok(found)
}

/// Rows of a tax invoice of type 14 (п. 208.2 ПКУ) for the services of a nonresident in a purchase
/// (act) or for a prepayment. The volume without VAT is the contract value converted at the NBU
/// rate on the date of the first event (п. 188.1, п. 190.2 ПКУ; П(С)БО 21 п. 5); VAT is charged on
/// top at the rate of the service, the basic one unless the service has a reduced rate.
pub(super) fn reverse_charge_rows(
    ctx: &dyn engine::BoundedReads,
    src: &Document,
) -> Result<Vec<Row>> {
    let contract = contract_key(src)?.contract;
    let rate = fx_rate(ctx, contract_currency_of(ctx, src)?, src.date)?;
    let to_uah = |a: CurAmount| cur(rate.convert(a));
    // Only the part of the source that raises the first event of the contract is taxed.
    let (before, after) = reverse_charge_cover(ctx, src)?;
    let (services, _goods, paid) = reverse_charge_contribution(ctx, src)?;
    let full = cur(services.checked_add(paid))?;
    let zero = CurAmount::zero(full.currency());
    let delta = cur(cur(cur(after.checked_sub(before))?.max_of(zero))?.min_of(full))?;
    let f = InvoiceRow::F;
    let card = ItemData::F;
    let mut rows = Vec::new();
    if is_purchase(ctx.app(), &src.doc_type) {
        let lines: Vec<(CatalogItem, Qty, CurAmount)> = service_rows_cur(ctx, src)?
            .into_iter()
            .filter(|(_, _, a)| a.is_positive())
            .collect();
        let partial = delta != full;
        let mut left = delta;
        let count = lines.len();
        for (i, (item, qty, line_cur)) in lines.into_iter().enumerate() {
            // When earlier payments cover a part, only the part of the first event that this
            // document raises is spread over the service rows pro rata.
            let net_cur = if !partial {
                line_cur
            } else if i + 1 == count {
                left
            } else {
                let share = (Exact::from(line_cur.amount()) * Exact::from(delta.amount()))
                    .checked_div(Exact::from(full.amount()))
                    // saturate: a purchase of zero amount has no share: zero
                    .map_or(Amount::ZERO, |e| e.round(Rounding::Kopeck));
                let share = CurAmount::new(share, full.currency());
                left = cur(left.checked_sub(share))?;
                share
            };
            let net = to_uah(net_cur)?;
            if !net.is_positive() {
                continue;
            }
            let mut row = Row::new();
            rows::set(&mut row, f.item, Ref::new(item.id));
            rows::set_taken(&mut row, f.description, item.name.clone());
            let code = [item.data.read(card.dkpp)?, item.data.read(card.uktzed)?]
                .into_iter()
                .flatten()
                .find(|c| !c.trim().is_empty())
                // saturate: an item without УКТ ЗЕД and ДКПП gives a blank code; the check of the
                // invoice asks for it
                .unwrap_or_default();
            rows::set_taken(&mut row, f.uktzed, code);
            if let Some(u) = item.data.read(card.unit)? {
                rows::set_taken(&mut row, f.unit, u);
            }
            // The quantity of the act does not correspond to a part of its amount.
            if qty.is_positive() && !partial {
                let qty = InvoiceQty::of_qty(qty);
                rows::set(&mut row, f.qty, qty);
                // графа 9 «ціна постачання без ПДВ» in hryvnias at the rate of the first event
                // (пп. «є» п. 201.1 ПКУ)
                if let Some(price) = rows::unit_price(net, qty, None) {
                    rows::set(&mut row, f.price, price);
                }
            }
            rows::set(&mut row, f.amount, NetAmount::from_amount(net));
            // The rate of the service is 7 % for the services of п. 193.1 «б» ПКУ named in the item
            // card, or of the kinds of п. 208.2 ПКУ («за ставкою 7 відсотків для послуг, визначених
            // абзацами четвертим - шостим підпункту "в" пункту 193.1») that the list of the core
            // names on the date of the first event (the adapted films after 01.04.2024 too).
            // Otherwise it is the basic 20 % (14 % is for agricultural goods only).
            let seven = engine::vat::supply::card_rate(&item)? == Some(VatRate::Seven)
                || engine::vat::recipient_reduced(
                    ctx,
                    src.date,
                    item.data.read(card.reduced_service)?,
                )?;
            let rate = if seven {
                VatRate::Seven
            } else {
                VatRate::Twenty
            };
            rows::set_taken(&mut row, f.vat_rate, rate);
            rows.push(row);
        }
    } else {
        let paid = to_uah(delta)?;
        if paid.is_positive() {
            // A prepayment includes no VAT, so the base is the whole amount (п. 208.2 ПКУ).
            let mut row = Row::new();
            rows::set_taken(
                &mut row,
                f.description,
                format!(
                    "Попередня оплата послуг нерезидента за {}",
                    match contract {
                        Some(c) => format!("договором «{}»", ctx.repr(&c.to_string())?),
                        None => "без договору".to_string(),
                    }
                ),
            );
            rows::set(&mut row, f.amount, NetAmount::from_amount(paid));
            rows::set_taken(&mut row, f.vat_rate, VatRate::Twenty);
            rows.push(row);
        }
    }
    Ok(rows)
}

/// The tax invoice of type 14 «на підставі» a purchase of services from a nonresident or a payment
/// to the nonresident. The engine checks who may draw it up before `new_draft` (`based_on_check`,
/// [`crate::invoices::documents::based_on::tax_invoice`]).
pub(super) fn reverse_charge_draft(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
    basis: &CapSource<DealView>,
) -> Result<()> {
    let src = &basis.doc;
    if let Some(reason) = reverse_charge_refusal(ctx, src)? {
        return Err(Error::business(reason));
    }
    // Reads the deal of the source strictly, as the posting does.
    Error::check(basis.problems.clone())?;
    let deal = &basis.view;
    let rows = reverse_charge_rows(ctx, src)?;
    if rows.is_empty() {
        return Err(Error::business(format!(
            "У документі «{}» немає сум за послуги нерезидента: заповніть суми послуг (або суму оплати), запишіть документ і створіть ПН типу 14 знову (п. 208.2 ПКУ)",
            ctx.repr(&src.id.to_string())?
        )));
    }
    let h = TaxInvoiceHeader::F;
    if let Some(cp) = deal.counterparty {
        rows::set(&mut doc.header, h.counterparty, cp);
    }
    if let Some(c) = deal.contract {
        rows::set(&mut doc.header, h.contract, c);
    }
    rows::set_taken(
        &mut doc.header,
        h.reason_type,
        ReasonType::NonresidentServices,
    );
    rows::set(
        &mut doc.header,
        h.first_event,
        if is_purchase(ctx.app(), &src.doc_type) {
            FirstEvent::Shipment
        } else {
            FirstEvent::Payment
        },
    );
    rows::set(
        &mut doc.header,
        h.source_document,
        engine::typed::Link::new(src.id),
    );
    doc.date = src.date;
    *doc.rows_mut(ROWS) = rows;
    doc.comment = format!(
        "ПДВ на послуги нерезидента (п. 208.2 ПКУ): {}",
        ctx.repr(&src.id.to_string())?
    );
    Ok(())
}

/// Entries and movements of a tax invoice of type 14 on its registration in ЄРПН: the tax credit Dt
/// 641 Ct 644 and, only when the tax invoice did not put its liability on 644, the closing of the
/// liabilities Dt 644 Ct 643. Both are dated with the registration (п. 198.1 «в», п. 198.6,
/// п. 201.10 ПКУ).
pub(super) fn reverse_charge_credit(
    ctx: &dyn PostingReads,
    doc: &Document,
    set: &mut MovementSet,
    h: &TaxInvoiceHeader,
    vat: Amount,
) -> Result<()> {
    let Some(rec) = erpn::submission(ctx, &doc.id)? else {
        return Ok(());
    };
    let Some(on) = rec
        .registered_at
        .filter(|_| rec.status == erpn::Submitted::Registered)
    else {
        return Ok(());
    };
    let moment = if on == doc.date {
        doc.moment()
    } else {
        Moment::new(on, doc.seq)
    };
    let (cp, contract) = (h.counterparty, h.contract);
    let credit = || acc::TAX_CREDIT.with((cp, contract));
    let content = format!(
        "{}, зареєстровано в ЄРПН {}",
        invoice_content("податковий кредит за ПН (послуги нерезидента)", doc),
        ua_date(on)
    );
    set.entry(
        acc::entry(acc::TAXES.with(Some(vat_tax_ref(ctx)?)), credit(), vat)
            .content(content.clone())
            .at(moment),
    );
    // The scheme «через податкову накладну» passes the liability through 643.
    if !engine::vat::liability::reverse_charge_on_644() {
        set.entry(
            acc::entry(
                credit(),
                acc::TAX_LIABILITIES.with((
                    cp,
                    contract,
                    engine::vat::balance_kind::tax_invoice_scheme_kind(ctx)?,
                )),
                vat,
            )
            .content(content)
            .at(moment),
        );
    }
    for m in register::movements(
        &InvoiceMovement {
            counterparty: cp,
            contract,
            direction: InvoiceDirection::In,
            kind: InvoiceKind::Invoice,
            basis: InvoiceBasis::ReverseCharge,
            positive: true,
        },
        &register_sums(doc.rows(ROWS))?,
    ) {
        set.movement(m.at(moment));
    }
    Ok(())
}

/// Warns about a tax invoice of type 14 at 7 % on services of a kind that the list of the core
/// marks as a disputed reading on its date (the adapted films after 01.04.2024,
/// [`engine::vat::recipient_rate_disputed`]). The warning says what the literal reading of п. 208.2
/// ПКУ costs on the volume of those rows ([`engine::vat::disputed_reduced_rate_warning`]).
pub(super) fn disputed_rate_warning(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Vec<engine::notice::Notice>> {
    let f = InvoiceRow::F;
    let mut base = Amount::ZERO;
    let mut first: Option<usize> = None;
    for (i, row) in doc.rows(ROWS).iter().enumerate() {
        if row.read(f.vat_rate)? != Some(VatRate::Seven) {
            continue;
        }
        let Some(item) = row.read(f.item)? else {
            continue;
        };
        let kind = match ctx.catalog_item_opt(&item.id())? {
            Some(card) => card.data.read(ItemData::F.reduced_service)?,
            None => None,
        };
        if !engine::vat::recipient_rate_disputed(ctx, doc.date, kind)? {
            continue;
        }
        if let Some(amount) = row.read(f.amount)? {
            base += amount.amount();
        }
        first.get_or_insert(i);
    }
    let Some(i) = first else {
        return Ok(Vec::new());
    };
    Ok(vec![
        engine::vat::disputed_reduced_rate_warning(ctx, doc.date, base)?
            .at(format!("{ROWS}[{i}].{}", f.item.name())),
    ])
}
