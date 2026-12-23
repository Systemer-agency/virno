//! Posting of «Надходження з переробки» (see the documentation of the type).

use engine::acc;
use engine::accounting::registers::vat_events::VatDirection;
use engine::core_catalogs::ContractData;
use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::settlements::{SettlementAccounts, SettlementMove, Side, load_document_deal};
use engine::stock::{Input, Less, StockAccounts, StockPlace, Valuation, ValueExt};
use engine::typed::{FieldSet, Kind, TableSet, TypedRow};

use super::{ProcessingReceiptHeader, ProcessingReceiptTables, line_or_first};
use crate::documents::codes::ProcessingReceipt;
use crate::documents::common::{
    EventExtra, Prices, SHIPMENT, VatEvents, line_no, load_agent, row_rate,
};

/// The prices of the processor's services: those of the contract if the processor is a VAT payer on
/// the date of the receipt, otherwise without VAT (its prices carry none).
pub(super) fn service_prices(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Prices> {
    let Some(contract) = doc.header.read(ProcessingReceiptHeader::F.contract)? else {
        return Ok(Prices::Included);
    };
    let Some(c) = ctx.catalog_item_opt(&contract.id())? else {
        return Ok(Prices::Included);
    };
    // The processor's status on the date of the receipt.
    let payer = match c.data.read(ContractData::F.counterparty)? {
        Some(cp) => match ctx.catalog_item_opt(&cp.id())? {
            Some(i) => engine::vat::counterparty_vat_payer_on(&i.data, doc.date)?,
            None => false,
        },
        None => false,
    };
    if !payer {
        return Ok(Prices::Without);
    }
    Prices::of_card(&c)
}

pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let h = ProcessingReceiptHeader::read(&doc.header)?;
    let tables = ProcessingReceiptTables::read(&doc.tables)?;
    let agent = load_agent(ctx, h.counterparty, h.contract, doc.date)?;
    let deal = load_document_deal(ctx, doc, Side::Supplier)?;
    let warehouse = h.warehouse;
    let accounts = SettlementAccounts::from_policy(&ctx.policy()?)?;
    let payable = accounts
        .supplier_account(deal.foreign_accounts())
        .to_string();
    let stock = StockAccounts::for_posting(ctx)?;
    let chart = ctx.chart()?;
    // The VAT on the services is a tax credit only when both are VAT payers (п. 198.1, 198.6 ПКУ);
    // otherwise it is part of the products' cost (НП(С)БО 9 п. 9).
    let recoverable = ctx.is_vat_payer(&doc.org, doc.date)? && agent.vat_payer_on_date;
    let vat_rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let prices = service_prices(ctx, doc)?;
    let parties = agent.parties();
    let products = &tables.products;
    let mut set = MovementSet::new();
    // Books the services of every product: Дт <рахунок продукції> Кт 631, Дт 644 Кт 631.
    let mut plus = vec![Amount::ZERO; products.len()];
    let mut product_accounts = Vec::with_capacity(products.len());
    for p in products {
        product_accounts.push((p.item, stock.of(ctx, &p.item.id())?));
    }
    let (mut total, mut vat_total) = (Amount::ZERO, Amount::ZERO);
    let mut events = VatEvents::default();
    // The VAT of each rate is computed on the total amount of the services at that rate.
    let mut lines = Vec::with_capacity(tables.services.len());
    for s in &tables.services {
        lines.push((
            s.amount,
            Some(row_rate(ctx, &vat_rates, s.vat_rate, Some(s.item))?),
        ));
    }
    let vats = prices.vats_of(&vat_rates, &lines);
    for ((s, (_, rate)), (vat, gross)) in tables.services.iter().zip(&lines).zip(vats) {
        let rate = *rate;
        let line = line_or_first(s.product_line);
        let Some(p) = usize::try_from(line - 1)
            // saturate: a line before the first is no line: the branch below refuses it
            .ok()
            .filter(|p| *p < products.len())
        else {
            continue;
        };
        let Some((item, account)) = product_accounts.get(p) else {
            continue;
        };
        let cost = if recoverable { gross - vat } else { gross };
        if let Some(sum) = plus.get_mut(p) {
            *sum += cost;
        }
        set.entry(
            GlEntry::between(
                engine::typed::Account::parse(account, &ctx.chart()?)?,
                engine::typed::Account::parse(&payable, &ctx.chart()?)?,
                cost,
            )
            .dr_by_kind(
                &chart,
                [(Item::CODE, item.id()), (Warehouse::CODE, warehouse.id())],
            )
            .cr_subs(parties)
            .content(format!("Послуги переробника, {}", doc.number)),
        );
        if recoverable && !vat.is_zero() {
            set.entry(
                GlEntry::between(
                    acc::TAX_CREDIT.account(),
                    engine::typed::Account::parse(&payable, &ctx.chart()?)?,
                    vat,
                )
                .dr_subs(parties)
                .cr_subs(parties)
                .content(format!("ПДВ у послугах переробника, {}", doc.number)),
            );
            events.add(rate, gross, vat);
        }
        total += gross;
        vat_total += vat;
    }
    if !total.is_zero() {
        set.movement(
            SettlementMove::of(&deal, Side::Supplier)
                .sign(1)
                .valued(kernel::Valued::in_uah(total))
                .vat(vat_total)
                .movement(),
        );
    }
    if recoverable {
        events.emit(
            &vat_rates,
            &mut set,
            &agent,
            VatDirection::In,
            SHIPMENT,
            ProcessingReceipt::CODE,
            EventExtra::None,
        );
    }
    // The products are valued at the processor's materials without their waste, plus the services
    // (Інструкція № 291, субрах. 206; НП(С)БО 16 п. 12; МР № 2 п. 2.13).
    let content = format!(
        "Продукція з переробки давальницької сировини, {}",
        doc.number
    );
    for (p, row) in products.iter().enumerate() {
        let Some((item, account)) = product_accounts.get(p) else {
            continue;
        };
        let mut inputs = Vec::new();
        for (m, mat) in tables.materials.iter().enumerate() {
            if line_or_first(mat.product_line) != line_no(p) {
                continue;
            }
            let mut less = Vec::new();
            for w in &tables.waste {
                if line_or_first(w.material_line) != line_no(m) {
                    continue;
                }
                less.push(Less {
                    to: StockPlace::stock(warehouse.id(), &stock.of(ctx, &w.item.id())?),
                    item: w.item.id(),
                    qty: w.qty,
                    amount: w.amount,
                });
            }
            inputs.push(Input {
                from: agent.place(),
                item: mat.item.id(),
                qty: mat.qty,
                less,
                line: line_no(m),
            });
        }
        if inputs.is_empty() {
            continue;
        }
        set.value(
            &chart,
            Valuation::ReceiptOfIssues {
                to: StockPlace::stock(warehouse.id(), account),
                item: item.id(),
                qty: row.qty,
                // saturate: a product line without services of the processor adds nothing to its cost
                plus: plus.get(p).copied().unwrap_or_default(),
                inputs,
                content: content.clone(),
            },
        );
    }
    Ok(set)
}
