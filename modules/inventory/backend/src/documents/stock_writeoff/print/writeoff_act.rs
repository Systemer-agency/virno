//! «Акт списання запасів», the default print form of «Списання товарів»
//! (`inventory.stock_writeoff`).
//!
//! Mandatory details (Art. 9 of Law 996-XIV): the title, number and date, the organization with the
//! «ЗАТВЕРДЖУЮ» of its director, the warehouse and its materially responsible person, the reason
//! and the basis of the write-off (the inventory list of a count), the commission that drew the act
//! up, the goods with item numbers, units, quantities, cost per unit and amounts with the debited
//! account and the expense item, the total in figures and words, the amount a culpable person
//! repays (Dt 375 Ct 716), the VAT liabilities of a conditional supply (п. 198.5 ПКУ: the base, the
//! VAT, Dt <expense account> Ct 643, the consolidated tax invoice of type 13), and the signatures
//! of the commission and of the responsible person. A write-off of natural loss prints its
//! calculation by the norms (the norm, the quantity issued between the counts, the allowed loss,
//! what is within and what is beyond the norm: Положення № 879, розд. IV п. 4; наказ № 88, дод. 4
//! п. 4). The amounts are the cost the costing calculator wrote for a posted document (an estimate
//! for a draft, which is printed with the «НЕ ПРОВЕДЕНО» watermark).

use engine::accounting::registers::vat_events::VatEventRecord;
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::{FieldSet, Kind};
use print::correspondence::Correspondence;
use print::data::{self, Col, Frame, PersonLine, Table};
use print::{format, words};
use serde::Serialize;

use crate::calculators::inventory_conditional as conditional;
use crate::documents::reason_label;
use crate::documents::stock_writeoff::{StockWriteoff, StockWriteoffHeader, StockWriteoffTables};
use crate::print::common::{
    Approval, act_responsible, approval, count_basis, document, item_text, source, unit_price,
    warehouse_text,
};

/// Code of the form.
pub const WRITEOFF_ACT: &str = "inventory.writeoff_act";

const TITLE: &str = "Акт списання запасів";
const TEMPLATE: &str = include_str!("../../../../templates/writeoff_act.typ");

/// «Акт списання запасів».
pub struct WriteoffAct;

/// The data of the form (`templates/writeoff_act.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WriteoffActData<'a> {
    frame: Frame,
    title: &'static str,
    number: &'a str,
    date: String,
    org: &'a Party,
    approval: Approval,
    warehouse: String,
    responsible: PersonLine,
    reason: &'static str,
    basis: String,
    opening: String,
    lines: Table,
    /// «Розрахунок природного убутку» (a write-off of natural loss).
    natural_loss: Option<Table>,
    count: usize,
    totals: Vec<(&'static str, String)>,
    words: String,
    recovery: Option<Recovery>,
    conditional: Option<ConditionalVat>,
    conclusion: &'a str,
    signatures: Vec<Value>,
}

/// The damages a culpable person repays (Dt 375 Ct 716).
#[derive(Serialize)]
struct Recovery {
    person: String,
    amount: String,
    /// The entries for the repayment by the culpable person (Дт 375 Кт 716).
    accounts: Correspondence,
}

/// The VAT liabilities of a conditional supply (п. 198.5 ПКУ).
#[derive(Serialize)]
struct ConditionalVat {
    base: String,
    vat: String,
    /// The VAT entries of the conditional supply.
    accounts: Correspondence,
    invoice: &'static str,
}

impl PrintForm for WriteoffAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(WRITEOFF_ACT, TITLE)
            .document(StockWriteoff::CODE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let h = StockWriteoffHeader::read_draft(&doc.header).strict()?;
        let warehouse = warehouse_text(ctx, h.warehouse, doc.date)?;
        let basis = count_basis(ctx, doc)?;
        let responsible = act_responsible(ctx, &basis, &warehouse, doc.date)?;
        let members = print::commission::members_of(ctx, &basis.commission, doc.date)?;
        let rows = doc.table_draft(StockWriteoffTables::F.goods).strict()?;
        let costs = rows
            .iter()
            // The cost column of the type: the rows of a posted document are read with the cost of
            // its entries, those of a draft with the estimate of its fill.
            // saturate: a blank estimate of a draft prints as zero, as the form shows it
            .map(|r| r.amount.unwrap_or_default())
            .collect::<Vec<Amount>>();

        let mut table = Table::new(vec![
            Col::center("№"),
            Col::text("Найменування", 2),
            Col::center("Номенкл. номер"),
            Col::center("Од. вим."),
            Col::number("Кількість"),
            Col::number("Ціна, грн"),
            Col::number("Сума, грн"),
            Col::center("Дебет рахунку"),
            Col::text("Стаття витрат", 1),
        ]);
        let mut total = Amount::ZERO;
        for (i, (row, cost)) in rows.iter().zip(costs).enumerate() {
            let item = item_text(ctx, row.item)?;
            // saturate: a blank quantity of a draft prints as zero, as the form shows it
            let qty = row.qty.unwrap_or_default();
            let address = row.expense.as_ref();
            let expense = match address.and_then(|a| a.analytics.get(ExpenseItem::CODE)) {
                Some(e) => ctx.repr(&e.to_string())?,
                None => String::new(),
            };
            total += cost;
            table.row(vec![
                (i + 1).to_string(),
                item.name,
                item.code,
                item.unit,
                format::qty(qty),
                format::price(unit_price(cost, qty)),
                format::amount(cost),
                // saturate: a draft without an address prints a blank account, as the form shows it
                address.map_or("", |a| a.account.code()).to_string(),
                expense,
            ]);
        }
        table.fit_width(data::PORTRAIT_WIDTH_MM);

        let recovery = match h.culpable_person {
            Some(p) => {
                // saturate: a culpable person with no amount to recover yet prints a zero amount,
                // which posting rejects
                let amount = h.recovery_amount.unwrap_or_default();
                Some(Recovery {
                    person: ctx.repr(&p.id().to_string())?,
                    amount: format!(
                        "{} грн ({})",
                        format::amount(amount),
                        words::words_uah(amount)
                    ),
                    accounts: Correspondence::document_selected(ctx, doc, |e| {
                        e.dr == engine::acc::DAMAGES_RECEIVABLE.code()
                    })?,
                })
            }
            None => None,
        };
        let natural_loss = natural_loss_table(ctx, doc)?;
        let conditional = conditional_vat(ctx, doc)?;
        let mut signatures = print::commission::signatures(&members);
        signatures.push(data::signatory_signature(
            "Матеріально відповідальна особа",
            responsible.as_ref(),
        ));

        let data = WriteoffActData {
            frame: Frame::document(ctx, doc, TITLE),
            title: TITLE,
            number: &doc.number,
            date: format::date_long(doc.date),
            org: &org,
            approval: approval(&org),
            warehouse: warehouse.with_address(),
            opening: format!(
                "{} склала цей акт про те, що наведені нижче запаси підлягають списанню.",
                print::commission::opening(&members, responsible.as_ref(), "")
            ),
            responsible: PersonLine::of(responsible.as_ref()),
            reason: reason_label(h.reason),
            basis: basis.text,
            lines: table,
            natural_loss,
            count: rows.len(),
            totals: vec![("Усього", format::amount(total))],
            words: words::words_uah(total),
            recovery,
            conditional,
            conclusion: &doc.comment,
            signatures,
        };
        source(TEMPLATE, &data, data::document_file_name(TITLE, doc))
    }
}

/// The document's table «Розрахунок природного убутку» (`None` if the table is empty).
fn natural_loss_table(ctx: &PrintCtx<'_>, doc: &Document) -> Result<Option<Table>> {
    let calc = doc
        .table_draft(StockWriteoffTables::F.natural_loss)
        .strict()?;
    if calc.is_empty() {
        return Ok(None);
    }
    let mut t = Table::new(vec![
        Col::text("Норма (група товарів)", 2),
        Col::number("Норма, %"),
        Col::number("Відпущено між інвентаризаціями"),
        Col::number("Природний убуток за нормою"),
        Col::number("Нестача групи"),
        Col::number("Списано раніше за цією інвентаризацією"),
        Col::number("У межах норми"),
        Col::number("Понад норму"),
    ]);
    for r in calc {
        let norm = match r.norm {
            Some(id) => ctx.repr(&id.id().to_string())?,
            None => String::new(),
        };
        // saturate: the columns of a computed row; a blank one prints as zero
        let qty = |q: Option<Qty>| q.unwrap_or_default();
        t.row(vec![
            norm,
            // saturate: the percent of a computed row
            format::decimal(r.percent.unwrap_or_default().value(), 3, 4),
            format::qty(qty(r.issued)),
            format::qty(qty(r.allowed)),
            format::qty(qty(r.shortage)),
            format::qty(qty(r.used_elsewhere)),
            format::qty(qty(r.applied)),
            format::qty(qty(r.shortage) - qty(r.applied)),
        ]);
    }
    t.fit_width(data::PORTRAIT_WIDTH_MM);
    Ok(Some(t))
}

/// The VAT liabilities of a conditional supply that the posted write-off charged (п. 198.5 ПКУ,
/// [`crate::calculators::inventory_conditional`]): the base, the VAT and the accounts; `null` if
/// there are none.
fn conditional_vat(ctx: &PrintCtx<'_>, doc: &Document) -> Result<Option<ConditionalVat>> {
    if doc.status != DocStatus::Posted {
        return Ok(None);
    }
    let accounts = Correspondence::document_selected(ctx, doc, |e| e.writer == conditional::CODE)?;
    let vat = accounts.total();
    if vat.is_zero() {
        return Ok(None);
    }
    let v = VatEventRecord::F;
    let base: Amount = ctx
        .recorder_movements(&doc.id)?
        .iter()
        .filter(|m| m.source == conditional::CODE && m.register == VatEventRecord::CODE)
        .map(|m| Ok(m.row.amount(v.amount_with_vat.name())? - m.row.amount(v.vat_amount.name())?))
        .sum::<Result<Amount>>()?;
    Ok(Some(ConditionalVat {
        base: format!("{} грн", format::amount(base)),
        vat: format!("{} грн ({})", format::amount(vat), words::words_uah(vat)),
        accounts,
        invoice: "зведена податкова накладна з типом причини 13 останнім днем місяця (п. 198.5 ПКУ)",
    }))
}
