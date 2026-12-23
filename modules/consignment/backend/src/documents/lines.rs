//! The table of goods of a print form: number, item, unit, quantity, price, amount (and VAT).

use engine::kinds::Contract;
use engine::prelude::*;
use engine::typed::{FieldId, Ref, TableId, TypedRow};
use print::data::{Col, Table};
use print::format;

use super::common::{A, G, Prices, prices_of_doc};
use crate::print::common::{costs_by_line, item_text, unit_price};

/// The goods of a priced document (передача, звіт, повернення) as printed, with the totals:
/// `(table, total with VAT, VAT)`. `table` is its goods table, `price` the price field of its rows,
/// `contract` the contract field of its header.
pub(crate) fn priced_table<R>(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    goods: TableId<R, impl Sized>,
    price: FieldId<Price, impl Sized>,
    contract: FieldId<Ref<Contract>, impl Sized>,
    with_vat: bool,
) -> Result<(Table, Amount, Amount)> {
    let mut cols = vec![
        Col::center("№"),
        Col::text("Найменування", 1),
        Col::center("Од. вим."),
        Col::number("Кількість"),
        Col::number("Ціна, грн"),
        Col::number("Сума, грн"),
    ];
    if with_vat {
        cols.push(Col::number("ПДВ, грн"));
    }
    let mut table = Table::new(cols);
    let (mut total, mut vat) = (Amount::ZERO, Amount::ZERO);
    let excluded = prices_of_doc(ctx, doc, contract)? == Prices::Excluded;
    for (i, row) in doc.rows(goods.name()).iter().enumerate() {
        let item = item_text(ctx, row.read(G.item)?)?;
        // saturate: a blank field of a draft prints as zero, as the form shows it
        let amount = row.read(A.amount)?.unwrap_or_default();
        // saturate: a blank field of a draft prints as zero, as the form shows it
        let row_vat = row.read(A.vat_amount)?.unwrap_or_default();
        total += if excluded { amount + row_vat } else { amount };
        vat += row_vat;
        let mut cells = vec![
            (i + 1).to_string(),
            item.name,
            item.unit,
            // saturate: a blank field of a draft prints as zero, as the form shows it
            format::qty(row.read(G.qty)?.unwrap_or_default()),
            // saturate: a blank field of a draft prints as zero, as the form shows it
            format::price(row.read(price)?.unwrap_or_default()),
            format::amount(amount),
        ];
        if with_vat {
            cells.push(format::amount(row_vat));
        }
        table.row(cells);
    }
    Ok((table, total, vat))
}

/// The goods of a document valued at cost (переробка, списання) as printed: item, unit, quantity,
/// unit cost and the amount at cost (the costing entries of a posted document); `(table, total)`.
pub(crate) fn cost_table<R>(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    goods: TableId<R, impl Sized>,
) -> Result<(Table, Amount)> {
    let rows = doc.rows(goods.name());
    let costs = costs_by_line(ctx, doc, rows.len())?;
    let mut table = Table::new(vec![
        Col::center("№"),
        Col::text("Найменування", 1),
        Col::center("Од. вим."),
        Col::number("Кількість"),
        Col::number("Облікова ціна, грн"),
        Col::number("Сума, грн"),
    ]);
    let mut total = Amount::ZERO;
    for (i, (row, cost)) in rows.iter().zip(costs).enumerate() {
        let item = item_text(ctx, row.read(G.item)?)?;
        // saturate: a blank field of a draft counts as zero, as in the form and in the
        // recalculation
        let qty = row.read(G.qty)?.unwrap_or_default();
        total += cost;
        table.row(vec![
            (i + 1).to_string(),
            item.name,
            item.unit,
            format::qty(qty),
            unit_price(cost, qty),
            format::amount(cost),
        ]);
    }
    Ok((table, total))
}
