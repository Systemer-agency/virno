//! The invariants of «Митна декларація (імпорт)» on its structure (`engine::typed::DocInvariants`):
//! the settlement account with the customs, the receipts of the rows (of one foreign contract; each
//! an import, posted, of the organization, not in a shop at sale prices, not later, its batch not
//! issued before the declaration), the NBU rate, the rows and the uniqueness of the number. The
//! pipeline runs them on posting with the generic checks, every error at once (1001).

use std::collections::BTreeMap;

use engine::core_catalogs::ItemKind;
use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants, FieldId, Kind, Ref, TableId, TypedRow, draft_in};
use kernel::Percent;

use super::{
    CUSTOMS_ACCOUNTS, CustomsDeclaration, CustomsDeclarationHeader, CustomsDeclarationTables,
    CustomsGoodsRow, DATE_FIELD, basis, customs_account, fx_rate, missing_rate_text,
};
use crate::documents::common::{GOODS, Side, collect, item_card, load_deal, no_rows, qty_by_item};
use crate::documents::purchase_receipt::{PurchaseReceipt, PurchaseReceiptHeader};
use crate::ports::retail_pricing::sale_store;

/// A declaration read as a draft.
type Draft = DocDraft<CustomsDeclaration>;

/// Read as a draft: its errors are reported together with the generic ones.
impl DocInvariants for CustomsDeclaration {
    type Reading = Draft;

    // Invariants run when the document is saved or posted (Phase::Commit), with posting reads.
    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let (h, t) = (CustomsDeclarationHeader::F, CustomsDeclarationTables::F);
        if doc.tables.goods.is_empty() {
            errors.push(no_rows(t.goods, false));
        }
        match doc.header.declaration_number.as_deref() {
            None => errors.push(
                h.declaration_number
                    .error("Вкажіть номер митної декларації"),
            ),
            // The same 18-character number as for export (наказ Мінфіну № 651, розд. II гл. 4,
            // графа A): the number of the declaration is a mandatory detail of the document that
            // gives the tax credit of the import (п. 198.6 ПКУ).
            Some(n) if !engine::vat::customs_number_ok(n.trim()) => errors.push(
                h.declaration_number
                    .error(engine::vat::CUSTOMS_NUMBER_FORMAT),
            ),
            Some(_) => {}
        }
        check_customs_account(doc, ctx, errors)?;
        collect(
            errors,
            load_deal(
                ctx,
                &doc.doc,
                Side::Supplier,
                h.counterparty.name(),
                h.contract.name(),
            ),
        )?;
        let mut receipts: BTreeMap<Id, Document> = BTreeMap::new();
        let mut first: Option<Document> = None;
        for (row, id) in named_receipts(doc) {
            let Some(r) = ctx.document_opt(&id)? else {
                errors.push(FieldError::new(
                    receipt_path(row),
                    "Документ надходження не знайдено",
                ));
                continue;
            };
            check_receipt(ctx, doc, &r, &receipt_path(row), errors)?;
            match &first {
                None => {
                    check_rate(ctx, doc, &r, errors)?;
                    first = Some(r.clone());
                }
                Some(f) => check_one_contract(ctx, f, &r, row, errors)?,
            }
            receipts.insert(id, r);
        }
        check_rows(ctx, doc, &receipts, errors)?;
        check_unique_number(ctx, doc, errors)?;
        Ok(())
    }
}

/// The path of the receipt of row `i` (`goods[0].receipt`).
fn receipt_path(i: usize) -> String {
    format!("{GOODS}[{i}].{}", CustomsGoodsRow::F.receipt.name())
}

/// The receipts the rows name, each once with its first row, in the order of the rows.
fn named_receipts(doc: &Draft) -> Vec<(usize, Id)> {
    let mut out: Vec<(usize, Id)> = Vec::new();
    for (i, row) in doc.tables.goods.iter().enumerate() {
        if let Some(r) = row.receipt
            && !out.iter().any(|(_, id)| *id == r.id())
        {
            out.push((i, r.id()));
        }
    }
    out
}

/// The receipts of one declaration are deliveries under one foreign contract: a declaration is
/// filled in for a consignment moved «на підставі одного зовнішньоекономічного договору
/// (контракту)» (Положення про митні декларації, постанова КМУ № 450, п. 17; Порядок № 651,
/// п. 6.1).
fn check_one_contract(
    ctx: &dyn engine::BoundedReads,
    first: &Document,
    other: &Document,
    row: usize,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    if first.doc_type != PurchaseReceipt::CODE || other.doc_type != PurchaseReceipt::CODE {
        // The wrong document is the error of its own row.
        return Ok(());
    }
    let contract = PurchaseReceiptHeader::F.contract;
    let (one, two) = (first.header.read(contract)?, other.header.read(contract)?);
    if one == two {
        return Ok(());
    }
    let name = |c: Option<Ref<engine::kinds::Contract>>| match c {
        Some(c) => Ok::<_, Error>(format!("«{}»", ctx.repr(&c.to_string())?)),
        None => Ok("без договору".to_string()),
    };
    errors.push(FieldError::new(
        receipt_path(row),
        format!(
            "Рядок {}: надходження за договором {}, а декларація — за договором {}. Одна митна декларація — товари одного зовнішньоекономічного договору (Положення № 450, п. 17): для іншого договору введіть окрему декларацію",
            row + 1,
            name(two)?,
            name(one)?
        ),
    ));
    Ok(())
}

/// The error message for a rejected customs settlement account.
fn customs_account_text(account: &str) -> String {
    if account == engine::acc::ADVANCES_ISSUED.code() {
        "Рахунок 371 — аванси, видані іншим підприємствам під поставку за договором; митні платежі (мито, ПДВ при ввезенні) — це розрахунки з бюджетом через митницю, їх обліковують на 377 «Розрахунки з іншими дебіторами» (Інструкція № 291, субрах. 371, 377). Оберіть 377 і проведіть передоплату митниці «Іншою операцією» Дт 377".to_string()
    } else {
        format!(
            "Рахунок {account} не підходить для розрахунків з митницею: митні платежі обліковуються на 377 «Розрахунки з іншими дебіторами» (Інструкція № 291, субрах. 377)"
        )
    }
}

fn check_customs_account(
    doc: &Draft,
    ctx: &dyn engine::BoundedReads,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let field = CustomsDeclarationHeader::F.customs_account;
    let account = customs_account(doc.header.customs_account.as_ref());
    if !CUSTOMS_ACCOUNTS.contains(&account.as_str()) {
        errors.push(field.error(customs_account_text(&account)));
    } else if !ctx.chart()?.is_leaf(&account) {
        errors.push(field.error(format!(
            "Рахунок {account} має субрахунки — оберіть субрахунок"
        )));
    }
    Ok(())
}

fn check_receipt(
    ctx: &dyn engine::PostingReads,
    doc: &Draft,
    receipt: &Document,
    field: &str,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let title = ctx
        .document_title(&receipt.id)?
        .unwrap_or_else(|| receipt.number.clone());
    if receipt.doc_type != PurchaseReceipt::CODE {
        errors.push(FieldError::new(
            field,
            format!("{title} не є документом «Надходження товарів і послуг»"),
        ));
        return Ok(());
    }
    if receipt.org != doc.doc.org {
        errors.push(FieldError::new(
            field,
            format!("{title} належить іншій організації"),
        ));
        return Ok(());
    }
    let base = draft_in::<PurchaseReceipt>(receipt.clone(), &engine::typed::Currencies::of(ctx));
    let warehouse = base.header.warehouse;
    if let Some(wh) = warehouse
        && let Some(store) = sale_store(ctx, &doc.doc.org, &wh)?
    {
        errors.push(FieldError::new(field, format!(
            "{title}: товари надійшли в магазин у цінах продажу «{}». Митне оформлення таких надходжень не підтримується: оприбуткуйте імпорт на склад і передайте в магазин документом модуля «Роздріб»",
            store.name
        )));
        return Ok(());
    }
    if !receipt.is_posted() || receipt.deletion_mark {
        errors.push(FieldError::new(
            field,
            format!(
                "{title} не проведено. Проведіть надходження товарів, а потім митну декларацію."
            ),
        ));
        return Ok(());
    }
    let Some(warehouse) = warehouse.filter(|_| !base.tables.goods.is_empty()) else {
        errors.push(FieldError::new(
            field,
            format!("У документі {title} немає товарів на складі: мито нема до чого віднести"),
        ));
        return Ok(());
    };
    // A declaration dated earlier than its receipt is lawful: the duty joins the batch on the date
    // of the receipt, before any issue of it. A later one must come before the goods leave the
    // warehouse.
    let d = &doc.doc;
    let earlier = d.date < receipt.date
        || (d.seq != 0 && d.date == receipt.date && d.moment() < receipt.moment());
    if !earlier {
        check_batch_not_issued(ctx, doc, receipt, &warehouse, &title, errors)?;
    }
    Ok(())
}

/// Checks that the NBU rate for the currency of the receipt's contract is in force on the date of
/// the declaration (Митний кодекс ст. 3¹ ч. 1; ПКУ п. 39¹.1): without it the hryvnias of the
/// declaration are unknown. It is checked whatever else is wrong with the receipt (even an unposted
/// one), so the accountant sees every error at once.
fn check_rate(
    ctx: &dyn engine::BoundedReads,
    doc: &Draft,
    receipt: &Document,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    if receipt.doc_type != PurchaseReceipt::CODE {
        return Ok(());
    }
    let currency = basis(ctx, receipt.clone())?.currency;
    if fx_rate(ctx, &currency, doc.doc.date)?.is_none() {
        errors.push(
            CustomsDeclarationHeader::F
                .rate
                .error(missing_rate_text(&currency, doc.doc.date)),
        );
    }
    Ok(())
}

/// The customs declaration releases imported goods into free circulation (Митний кодекс України,
/// ст. 74 ч. 1), so the goods of the receipt may not leave the warehouse before it. A declaration
/// dated after a write-off from the batch of its receipt would leave the duty and the excise on the
/// stock account without the goods, although they belong to the cost of the goods already sold
/// (П(С)БО 9 п. 9). FIFO reads the batch of the receipt. The average method keeps no batches, so
/// there the goods count as issued when the warehouse issued more than it had without the receipt
/// ([`first_issue_beyond_other_stock`]).
fn check_batch_not_issued(
    ctx: &dyn engine::PostingReads,
    draft: &Draft,
    receipt: &Document,
    warehouse: &Ref<Warehouse>,
    title: &str,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let doc = &draft.doc;
    let mut items: Vec<Ref<Item>> = Vec::new();
    // The rows of this receipt.
    let rows = draft
        .tables
        .goods
        .iter()
        .filter(|r| r.receipt.is_some_and(|x| x.id() == receipt.id));
    for item in rows.filter_map(|r| r.item) {
        if !items.contains(&item) {
            items.push(item);
        }
    }
    let average =
        ctx.policy(&doc.org, receipt.date)?.inventory_method == engine::InventoryMethod::Average;
    for item in items {
        if average {
            if let Some(first) =
                first_issue_beyond_other_stock(ctx, doc, receipt, warehouse, &item)?
            {
                let on = kernel::format_date_ua(first);
                errors.push(FieldError::new(
                    DATE_FIELD,
                    format!(
                        "Товар «{}» з {title} вибув зі складу {on}, раніше за митну декларацію: того дня зі складу вибуло більше, ніж було без цієї партії. Імпортний товар реалізують чи списують лише після митного оформлення, а мито й акциз входять до собівартості саме цього товару. Вкажіть дату декларації не пізніше {on}.",
                        ctx.repr(&item.to_string())?
                    ),
                ));
            }
            continue;
        }
        let filter = DimFilter::new()
            .eq("warehouse", warehouse)
            .eq("item", item)
            .eq("batch", receipt.id);
        let first = ctx
            .movements(
                &MovementQuery::new("stock", doc.org)
                    .filter(filter)
                    .through(MomentBound::end_of_day(doc.date)),
            )?
            .into_iter()
            // A new declaration is placed after the documents of its day.
            .filter(|m| {
                m.sign < 0
                    && if doc.seq != 0 {
                        m.moment < doc.moment()
                    } else {
                        m.moment.date <= doc.date
                    }
            })
            .map(|m| m.moment.date)
            .min();
        if let Some(first) = first {
            let on = kernel::format_date_ua(first);
            errors.push(FieldError::new(
                DATE_FIELD,
                format!(
                    "Товар «{}» з {title} вибув зі складу {on}, раніше за митну декларацію. Імпортний товар реалізують чи списують лише після митного оформлення, а мито й акциз входять до собівартості саме цього товару. Вкажіть дату декларації не пізніше {on}.",
                    ctx.repr(&item.to_string())?
                ),
            ));
        }
    }
    Ok(())
}

/// Average method: the date of the first issue after the receipt (up to the declaration) at
/// which the warehouse had issued more of `item` than it held without the receipt, i.e. the
/// imported goods themselves had left before their customs clearance.
fn first_issue_beyond_other_stock(
    ctx: &dyn engine::PostingReads,
    doc: &Document,
    receipt: &Document,
    warehouse: &Ref<Warehouse>,
    item: &Ref<Item>,
) -> Result<Option<chrono::NaiveDate>> {
    let filter = DimFilter::new().eq("warehouse", warehouse).eq("item", item);
    let mut running = ctx
        .balance_total(
            "stock",
            &doc.org,
            MomentBound::Before(receipt.moment()),
            &filter,
        )?
        .qty(engine::stock::register::StockRecord::F.qty.name())?;
    let mut moves = ctx.movements(
        &MovementQuery::new("stock", doc.org)
            .filter(filter)
            .after(MomentBound::Through(receipt.moment()))
            .through(MomentBound::end_of_day(doc.date)),
    )?;
    moves.retain(|m| {
        m.recorder_id != receipt.id
            && m.recorder_id != doc.id
            // A new declaration is placed after the documents of its day.
            && if doc.seq != 0 {
                m.moment < doc.moment()
            } else {
                m.moment.date <= doc.date
            }
    });
    moves.sort_by_key(|m| m.moment);
    for m in moves {
        let q = m
            .row
            .qty(engine::stock::register::StockRecord::F.qty.name())?;
        if m.sign < 0 {
            running -= q;
            if running.is_negative() {
                return Ok(Some(m.moment.date));
            }
        } else {
            running += q;
        }
    }
    Ok(None)
}

fn check_rows(
    ctx: &dyn engine::BoundedReads,
    doc: &Draft,
    receipts: &BTreeMap<Id, Document>,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    // What each receipt brought, with its title.
    let mut received: BTreeMap<Id, (BTreeMap<Id, Qty>, String)> = BTreeMap::new();
    for (id, r) in receipts {
        if r.doc_type == PurchaseReceipt::CODE {
            let title = ctx
                .document_title(&r.id)?
                .unwrap_or_else(|| r.number.clone());
            received.insert(*id, (qty_by_item(r, GOODS)?, title));
        }
    }
    let (goods, g) = (CustomsDeclarationTables::F.goods, CustomsGoodsRow::F);
    for (i, row) in doc.tables.goods.iter().enumerate() {
        let invoice_value = row.invoice_value.map(|v| v.amount());
        not_negative(
            errors,
            goods,
            i,
            g.invoice_value,
            invoice_value,
            "фактурна вартість",
        );
        not_negative(
            errors,
            goods,
            i,
            g.additions,
            row.additions,
            "витрати, що включаються до митної вартості,",
        );
        not_negative(errors, goods, i, g.duty, row.duty, "мито");
        not_negative(errors, goods, i, g.excise, row.excise, "акцизний податок");
        if row
            .duty_rate
            .is_some_and(|r| r.is_negative() || r > Percent::HUNDRED)
        {
            errors.push(goods.row_error(i, g.duty_rate, "ставка мита має бути від 0 до 100 %"));
        }
        if !invoice_value.is_some_and(Amount::is_positive)
            && !row.additions.is_some_and(Amount::is_positive)
        {
            errors.push(goods.row_error(i, g.invoice_value, "вкажіть фактурну вартість товару"));
        }
        // The quantity this declaration clears (the declarations of a receipt together clear at
        // most what it brought, the rule `trade.customs_declarations_cover_receipt`).
        if !row.qty.is_some_and(|q| q.is_positive()) {
            errors.push(goods.row_error(
                i,
                g.qty,
                "вкажіть кількість товару, яку оформлює ця декларація (більше нуля)",
            ));
        }
        let Some(item) = row.item else {
            continue;
        };
        // Any stock item is declared (goods, materials, products; Митний кодекс: any movable thing;
        // ПКУ пп. «в» п. 185.1, п. 190.1), but not a service; the duty joins the stock account of
        // the item's kind (П(С)БО 9 п. 9).
        let service = match item_card(ctx, item)? {
            Some(c) => ItemKind::of(&c)? == ItemKind::Service,
            None => false,
        };
        if service {
            errors.push(goods.row_error(
                i,
                g.item,
                format!(
                    "«{}» — послуга; митна декларація оформлюється лише на товари",
                    ctx.repr(&item.to_string())?
                ),
            ));
        } else if let Some((brought, receipt_title)) =
            row.receipt.and_then(|r| received.get(&r.id()))
            && !brought.contains_key(&item.id())
        {
            errors.push(goods.row_error(
                i,
                g.item,
                format!(
                    "товару «{}» немає в документі {receipt_title}",
                    ctx.repr(&item.to_string())?
                ),
            ));
        }
    }
    Ok(())
}

/// «<Товари, рядок N>: <label> не може бути від'ємною сумою» of a negative amount of a row.
fn not_negative<T, V: ?Sized>(
    errors: &mut Vec<FieldError>,
    table: TableId<T, impl Sized>,
    i: usize,
    field: FieldId<V, impl Sized>,
    value: Option<Amount>,
    label: &str,
) {
    if value.is_some_and(Amount::is_negative) {
        errors.push(table.row_error(i, field, format!("{label} не може бути від'ємною сумою")));
    }
}

fn check_unique_number(
    ctx: &dyn engine::PostingReads,
    doc: &Draft,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let field = CustomsDeclarationHeader::F.declaration_number;
    let Some(number) = doc.header.declaration_number.as_deref().map(str::trim) else {
        return Ok(());
    };
    let filter = DocFilter {
        org: Some(doc.doc.org),
        types: Some(vec![CustomsDeclaration::CODE.to_string()]),
        status: Some(DocStatus::Posted),
        ..Default::default()
    };
    let mut taken = None;
    for d in ctx.all_documents(&filter)? {
        if d.id != doc.doc.id && d.header.read(field)?.is_some_and(|n| n.trim() == number) {
            taken = Some(d);
            break;
        }
    }
    if let Some(other) = taken {
        errors.push(field.error(format!(
            "Митну декларацію {number} уже відображено документом {}",
            ctx.document_title(&other.id)?
                .unwrap_or_else(|| other.number.clone())
        )));
    }
    Ok(())
}
