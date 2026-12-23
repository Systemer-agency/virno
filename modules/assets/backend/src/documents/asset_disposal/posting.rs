//! Posting of «Вибуття необоротних активів» (see the documentation of the document). For every
//! asset: the depreciation of the month and the rest of a low-value asset, the write-off of the
//! accumulated depreciation and of the residual value (through 286 for a sale), and the tax
//! register. For a sale also: the buyer's debt with the advance offset, the VAT liabilities and the
//! minimum VAT base.

use engine::acc;
use engine::analytics::Analytics;
use engine::core_catalogs::IncomeItem;
use engine::fx::RowCur;
use engine::kinds::{Contract, ExpenseItem};
use engine::prelude::*;
use engine::settlements::{self, SettlementAccounts, SettlementMove, Side, with_cur};
use engine::typed::{FieldSet, Kind, Ref, RegisterRecord, TypedRow};
use engine::vat::VatEvent;
use engine::vat::math::LinesBase;

use super::min_base::{Floor, min_base_applies, post_min_base, vat_floor};
use super::{
    DISPOSAL, DebtAccount, DisposalHeader, DisposalLine, DisposalOp, DisposalTables,
    residual_account_of,
};
use super::{compensating, liquidation_vat, non_business};
use crate::closing::depreciation::accrual::{
    FinalMonth, accrue_final_month, depreciation_address, push_accrual,
};
use crate::documents::common::{
    UahLine, VatLine, end_suspension, line_vats, row_card, row_error, supply_events_by_rate,
    valuation_of,
};
use crate::domain::accrual::Balances;
use crate::model::AssetCard;
use crate::model::accounts::HELD_ACCOUNT;
use crate::queries::state;
use crate::registers::{HeldRecord, InUseRecord, TaxOp, TaxRecord};

/// The posting of the document (`DocumentType::post`).
pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let org = ctx.org();
    let h = DisposalHeader::read(&doc.header)?;
    let lines = doc.table(DisposalTables::F.assets)?;
    let kind = h.kind.kind();
    let sale = matches!(h.kind, DisposalOp::Sale { .. });
    let period = Period::of(doc.date);
    // A blank cost address of the residual value takes the account of the kind and the item
    // «Списання необоротних активів».
    let residual_account = residual_account_of(h.expense.as_ref(), kind);
    let mut residual_analytics = h
        .expense
        .as_ref()
        .map(|a| a.analytics.clone())
        // saturate: a blank address has no values; the item «Списання необоротних активів» is used
        // below
        .unwrap_or_default();
    if residual_analytics.get(ExpenseItem::CODE).is_none()
        && let Some(item) = ExpenseItem::ASSET_DISPOSAL.find(ctx)?
    {
        residual_analytics =
            Analytics::of([(ExpenseItem::CODE, item.id())])?.over(&residual_analytics);
    }
    let disposal_item = residual_analytics
        .get(ExpenseItem::CODE)
        .map(Ref::<ExpenseItem>::new);
    let chart = ctx.chart()?;
    let what = match h.kind {
        DisposalOp::Sale { .. } => "Продаж",
        DisposalOp::Liquidation => "Ліквідація",
    };
    let accrue = h.accrue_depreciation != Some(false);
    let asset_field = DisposalLine::F.asset.name();
    let mut set = MovementSet::new();
    // Holds the minimum base and the price of the rows of a sale (п. 188.1 ПКУ).
    let mut floors: Vec<Floor> = Vec::new();
    // ПКУ п. 189.9: a liquidation that a VAT payer decided on is a supply. A shortage found by a
    // count (the residual value on 947) is not a liquidation by the decision of the payer; its
    // liabilities are those of пп. «г» п. 198.5 ([`non_business`]).
    let liquidation_liable = !sale
        && !liquidation_vat::is_shortage(&residual_account)
        && liquidation_vat::liable(
            ctx.is_vat_payer(&org, doc.date)?,
            // saturate: a document saved before the field existed has no ground, the default of the
            // field
            h.vat_exemption.unwrap_or_default(),
        );
    // п. 198.5 ПКУ does not apply to an exempt sale under a contract whose benefit the law takes
    // out of it on the date (by the code of the contract; пп. «б» п. 198.5: п. 197.11; підрозд. 2
    // розд. XX: п. 26, пп. 4 і 5 п. 32, …; the list `vat_benefit_exclusions` with its condition of
    // the state contract). An asset has no benefit code in its card, so only the contract names it:
    // the same code that графа 9 of its tax invoice and Д4 read.
    let excluded = match &h.kind {
        DisposalOp::Sale {
            contract: Some(contract),
        } => engine::vat::benefits::compensation_excluded(ctx, doc.date, Some(*contract), None)?,
        DisposalOp::Sale { contract: None } | DisposalOp::Liquidation => None,
    };
    for (i, line) in lines.iter().enumerate() {
        let card = row_card(ctx, &org, i, line.asset)?;
        let usage = state::usage(ctx, &org, card.id, ctx.at())?;
        let mut b = state::balances(ctx, &org, &card, ctx.at())?;
        if sale {
            let floor = vat_floor(ctx, &org, &card, doc.date, ctx.at())?;
            // п. 198.5 ПКУ: an asset bought with VAT and sold exempt or outside the object gives
            // the compensating liabilities on the same balance value (п. 189.1 ПКУ).
            if let Some(use_) = compensating::use_of(line)
                && !(use_ == engine::vat::conditional::Use::Exempt && excluded.is_some())
                && ctx.is_vat_payer(&org, doc.date)?
            {
                let choice = compensating::resolve(
                    ctx,
                    &org,
                    &card,
                    doc.date,
                    Some(engine::typed::AnyDocRef(doc.id)),
                    (line.input_vat, line.credit_share),
                )?;
                // Covers an asset bought before the registration as a VAT payer (and improved after
                // it with the credit) and liabilities already charged by an earlier start of the
                // use in untaxed supplies (`fill` proposes the same).
                let Some(choice) = choice else {
                    return Err(row_error(
                        i,
                        DisposalLine::F.input_vat.name(),
                        compensating::INPUT_VAT_REQUIRED,
                    ));
                };
                if let Some(rate) = choice.input.rate() {
                    let Some(base) = choice.base(floor) else {
                        return Err(row_error(
                            i,
                            DisposalLine::F.credit_share.name(),
                            compensating::SHARE_REQUIRED,
                        ));
                    };
                    compensating::post(
                        ctx,
                        &engine::vat::VatRates::on(ctx, doc.date)?,
                        &mut set,
                        (&card, use_, rate),
                        base,
                        compensating::Acquisition::of(
                            ctx,
                            &org,
                            card.id,
                            line.acquisition_invoice.as_deref(),
                        )?,
                    )?;
                }
            }
            floors.push(Floor {
                rate: line.vat_rate,
                floor,
                net: line.net(),
                title: card.title(),
                content: None,
            });
        }
        // пп. «г» п. 198.5 ПКУ: a shortage or a written-off low-value asset gives the liabilities
        // on the balance (residual) value at the start of the month (п. 189.1 ПКУ,
        // [`non_business`]). An asset that is no longer in the books is rejected below with its own
        // text.
        if !sale
            && (usage.in_use || usage.held_for_sale.is_some())
            && let Some(ground) = non_business::ground(
                &card,
                ctx.is_vat_payer(&org, doc.date)?,
                &residual_account,
                // saturate: a document saved before the field existed has no ground, the default of
                // the field
                h.vat_exemption.unwrap_or_default(),
            )
        {
            let floor = vat_floor(ctx, &org, &card, doc.date, ctx.at())?;
            if floor.is_positive() {
                let choice = compensating::resolve(
                    ctx,
                    &org,
                    &card,
                    doc.date,
                    Some(engine::typed::AnyDocRef(doc.id)),
                    (line.input_vat, line.credit_share),
                )?;
                // Covers an asset bought before the registration and liabilities already charged
                // (`fill` proposes the same).
                let Some(choice) = choice else {
                    return Err(row_error(
                        i,
                        DisposalLine::F.input_vat.name(),
                        non_business::INPUT_VAT_REQUIRED,
                    ));
                };
                if let Some(rate) = choice.input.rate() {
                    let Some(base) = choice.base(floor) else {
                        return Err(row_error(
                            i,
                            DisposalLine::F.credit_share.name(),
                            compensating::SHARE_REQUIRED,
                        ));
                    };
                    compensating::post_on(
                        ctx,
                        &engine::vat::VatRates::on(ctx, doc.date)?,
                        &mut set,
                        (&card, non_business::USE, rate),
                        (
                            base,
                            compensating::Acquisition::of(
                                ctx,
                                &org,
                                card.id,
                                line.acquisition_invoice.as_deref(),
                            )?,
                        ),
                        (
                            DISPOSAL,
                            &format!("пп. «г» п. 198.5 ПКУ: {}", ground.what()),
                        ),
                        (&residual_account, disposal_item.map(|i| i.to_string())),
                    )?;
                }
            }
        }
        let residual = engine::typed::Account::parse(&residual_account, &ctx.chart()?)?;
        let write_off = |set: &mut MovementSet, credit: engine::typed::Account, amount: Amount| {
            set.entry(
                GlEntry::between(residual.clone(), credit, amount)
                    .dr_analytics(&chart, &residual_analytics)
                    .cr_subs([card.id])
                    .content(format!(
                        "Списання залишкової вартості: {what} {}",
                        card.title()
                    )),
            );
        };
        if usage.held_for_sale.is_some() {
            if card.tax_one_off() {
                // 50/50 in tax accounting: the second half at the removal from the balance.
                let tax_rest = b.tax_book_value().max_of(Amount::ZERO);
                if !tax_rest.is_zero() {
                    set.movement(TaxRecord::accrual(card.id, TaxOp::Accrual, tax_rest).receipt());
                }
                b.tax_accumulated += tax_rest;
            }
            write_off(&mut set, HELD_ACCOUNT.account(), b.held_for_sale);
            set.movement(HeldRecord::one(card.id).expense());
            // The book residual value moved to 286 leaves with the asset. Row 1.1.2 of this month
            // is this value, not the balance of 286 written off above (the valuation of 286 gave no
            // differences). The operation marks the disposal from 286 even at zero.
            set.movement(TaxRecord::held(card.id, b.held_book).expense());
            if liquidation_liable && liquidation_vat::is_fixed_asset(&card) {
                liquidation_vat::post(
                    ctx,
                    &engine::vat::VatRates::on(ctx, doc.date)?,
                    &mut set,
                    (&card, line),
                    b.held_for_sale,
                    (&residual_account, disposal_item),
                )?;
            }
        } else {
            let (true, Some(commissioned_on)) = (usage.in_use, usage.commissioned_on) else {
                return Err(row_error(
                    i,
                    asset_field,
                    format!(
                        "{} не перебуває в експлуатації і не утримується для продажу (не введений або вже вибув)",
                        card.title()
                    ),
                ));
            };
            depreciate_last_month(
                ctx,
                &mut set,
                &card,
                commissioned_on,
                period,
                accrue,
                &mut b,
            )?;
            set.entry(
                GlEntry::between(
                    card.class.depreciation_account.account(),
                    card.account.clone(),
                    b.accumulated,
                )
                .dr_subs([card.id])
                .cr_subs([card.id])
                .content(format!("Списання зносу: {what} {}", card.title())),
            );
            if sale {
                set.entry(
                    GlEntry::between(HELD_ACCOUNT.account(), card.account.clone(), b.book_value())
                        .dr_subs([card.id])
                        .cr_subs([card.id])
                        .content(format!(
                            "Переведення до утримуваних для продажу {}",
                            card.title()
                        )),
                );
                write_off(&mut set, HELD_ACCOUNT.account(), b.book_value());
            } else {
                write_off(&mut set, card.account.clone(), b.book_value());
                if liquidation_liable && liquidation_vat::is_fixed_asset(&card) {
                    liquidation_vat::post(
                        ctx,
                        &engine::vat::VatRates::on(ctx, doc.date)?,
                        &mut set,
                        (&card, line),
                        b.book_value(),
                        (&residual_account, disposal_item),
                    )?;
                }
            }
            end_suspension(ctx, &org, card.id, ctx.at(), &mut set)?;
            set.movement(InUseRecord::one(card.id).expense());
        }
        // The tax residual value leaves with the asset, also with an asset held for sale: it has
        // stayed in the register since the reclassification. This is row 1.2.2.
        set.movement(TaxRecord::written_off(card.id, b.tax_cost, b.tax_accumulated).expense());
    }
    if let DisposalOp::Sale { .. } = h.kind {
        let op = DisposalOp::F;
        let cp = doc.header.read_req(DisposalHeader::F.counterparty)?.id();
        let contract = doc.header.read_req(op.contract)?.id();
        let parties = [cp, contract];
        let income_item = match h.income_item {
            Some(item) => Some(item),
            None => IncomeItem::ASSET_SALE.find(ctx)?,
        };
        let income_subs: Vec<String> = income_item.iter().map(Ref::to_string).collect();
        // An organization that is not a VAT payer charges no VAT (ПКУ ст. 180).
        let payer = ctx.is_vat_payer(&org, doc.date)?;
        let rates = engine::vat::VatRates::on(ctx, doc.date)?;
        // Collects the prices and the VAT of the rows in the currency of the contract.
        let mut rows = Vec::with_capacity(lines.len());
        let mut gross_cur = Amount::ZERO;
        for (line, vat) in lines.iter().zip(line_vats(&rates, &lines, payer)) {
            let net = line.net();
            gross_cur += net + vat;
            rows.push(RowCur {
                total: net + vat,
                vat,
                rate: line.vat_rate,
            });
        }
        let deal =
            settlements::deal::deal_of(ctx, cp, &ctx.catalog_item_of(Contract::CODE, &contract)?)?;
        // The buyer's debt in hryvnias: the part that an advance received covers is at the hryvnias
        // of the advance (681, a non-monetary item), the rest at the NBU rate of the date (НП(С)БО
        // 21 п. 5, 6). The VAT of every row is that of its base in hryvnias.
        let balance = settlements::balance(
            ctx,
            engine::typed::Ref::new(cp),
            engine::typed::Ref::new(contract),
            Side::Customer,
        )?;
        let v = valuation_of(ctx, &deal, balance, gross_cur)?;
        let uah = v.rows(&rates, &rows, payer.then_some(LinesBase::Net))?;
        let gross = v.total_uah;
        let vat_total = uah.iter().fold(Amount::ZERO, |a, u| a + u.vat);
        // The minimum base compares the base in hryvnias with the balance value (п. 188.1 ПКУ).
        for (f, u) in floors.iter_mut().zip(&uah) {
            f.net = u.base;
        }
        let bases: Vec<UahLine> = rows
            .iter()
            .zip(&uah)
            .map(|(r, u)| UahLine {
                net: u.base,
                rate: r.rate,
            })
            .collect();
        let with_settlements = h.debt_account == Some(DebtAccount::Customers);
        // Takes the customer debt account of the core service of settlements (361 or the policy
        // section `settlement_accounts`), the one the cash module closes with the payment.
        let accounts = SettlementAccounts::for_org(ctx, &org, doc.date)?;
        let debt_account = if with_settlements {
            // 362 for a nonresident buyer, 361 for a domestic one (also in a currency)
            accounts
                .customer_account(deal.foreign_accounts())
                .to_string()
        } else {
            OTHER_DEBTORS.code().to_string()
        };
        // The debt of a contract in a foreign currency carries the currency amount (362 and 377
        // keep the currency, Інструкція № 291 вступ до класу 3).
        set.entry(with_cur(
            GlEntry::between(
                engine::typed::Account::parse(&debt_account, &ctx.chart()?)?,
                acc::OTHER_CURRENT_ASSET_SALES_INCOME.account(),
                gross,
            )
            .dr_subs(parties)
            .cr_subs(income_subs.clone())
            .content("Дохід від продажу необоротних активів"),
            true,
            v.total,
        ));
        // An advance received earlier under the contract (a negative customer balance in
        // `settlements`) is offset against the debt up to min(advance, total): this is the advance
        // on 681 (an overpayment on the credit of 361 is settled by 361 itself). The VAT of the
        // advance follows the money received.
        let offset = v.offset;
        let first_event = settlements::advance_offset_in(balance.register_only(), v.total)?;
        // Computes the VAT that the advance covers; the rest is at the hryvnias of the valuation
        // (the rest of a currency at the rate of the date). This is the shared rule of the sales.
        let lines: Vec<(&str, Amount, Amount)> = rows
            .iter()
            .zip(&uah)
            .map(|(r, u)| {
                let code = match r.rate {
                    Some(rate) => rate.code(),
                    // A row without a rate bears no VAT, so there is nothing to cover.
                    None => "",
                };
                (code, u.total, u.vat)
            })
            .collect();
        let covered_vat: Amount = engine::vat::liability::covered_by_advance_valued(
            &rates,
            &lines,
            &v,
            first_event.cur(),
        )?
        .into_iter()
        .sum();
        if with_settlements {
            // Dt 681 Ct 361 (362); the whole debt is a `settlements` movement
            if let Some(e) = settlements::offset_advance_valued(
                Side::Customer,
                &accounts,
                &deal,
                offset,
                "Залік авансу, одержаного від покупця",
            ) {
                set.entry(e);
            }
            set.movement(
                SettlementMove::new(Side::Customer, cp, contract)
                    .valued(v.valued())
                    .vat(vat_total)
                    .movement(),
            );
        } else if !offset.is_zero() {
            // The debt stays on 377 outside the register. The advance is offset Dt 681 Ct 377, and
            // only this offset moves `settlements` (it closes the advance and the VAT inside it).
            // The VAT of the first event of the sale is reported in the attributes (`settles`), as
            // the shipment of the document says.
            set.entry(with_cur(
                GlEntry::between(
                    engine::typed::Account::parse(accounts.advance(Side::Customer), &ctx.chart()?)?,
                    OTHER_DEBTORS.account(),
                    offset.uah(),
                )
                .dr_subs(parties)
                .cr_subs(parties)
                .content("Залік авансу, одержаного від покупця"),
                false,
                offset.cur(),
            ));
            set.movement(
                SettlementMove::new(Side::Customer, cp, contract)
                    .valued(offset)
                    .vat(balance.register_only().advance_vat_share(offset.uah()))
                    .settles(vat_total)
                    .movement(),
            );
        }
        // The VAT of the advance offset is closed against the income (Дт 712 Кт 643), the rest is
        // the liability of the sale (Дт 712 Кт 641).
        for e in engine::vat::liability::supply(
            GlEntry::between(
                acc::OTHER_CURRENT_ASSET_SALES_INCOME.account(),
                acc::TAX_LIABILITIES.account(),
                vat_total,
            )
            .dr_subs(income_subs)
            // The part closed on 643 is «ПДВ авансу».
            .cr_subs(engine::vat::balance_kind::subs(
                cp,
                contract,
                &engine::vat::balance_kind::kind_id(ctx, engine::vat::Kind643::Advance)?,
            ))
            .content("Податкові зобов'язання з ПДВ від продажу необоротних активів"),
            covered_vat,
            engine::vat::liability::vat_tax_id(ctx)?.as_deref(),
        ) {
            set.entry(e);
        }
        let events = if payer {
            supply_events_by_rate(&rates, &bases)
        } else {
            Vec::new()
        };
        for (rate, gross, vat) in events {
            // An asset sold as «Не є об'єктом оподаткування» is a good that lies outside the
            // customs territory (пп. «а» п. 185.1, пп. «а» п. 186.1 ПКУ) and is not shown in the
            // VAT return: no event for line 5, Д4 or the share of ст. 199 (ЗІР 101.24 № 42881,
            // № 43591). Its compensating liabilities of пп. «а» п. 198.5 stay (`compensating`).
            if rate == engine::vat::VAT_NOT_OBJECT {
                continue;
            }
            let event = "SHIPMENT";
            set.movement(
                VatEvent::out(event)
                    .party(cp, contract)
                    .amounts(gross, vat)
                    .rate(&rates, &rate)
                    .movement(),
            );
        }
        if min_base_applies(ctx, &org, doc.date)? {
            // The entries already hold the VAT of the minimum base; its total is needed by the
            // return of a lease.
            let _vat: Amount = post_min_base(ctx, &rates, &mut set, (parties, DISPOSAL), floors)?;
        }
    }
    Ok(set)
}

/// 377 «Розрахунки з іншими дебіторами» (Наказ 291).
use engine::acc::OTHER_DEBTORS;

/// Depreciation of an asset in use for the month of its disposal: the rest of the cost (the second
/// half of 50/50) for low-value assets, otherwise the month's depreciation when `accrue` is set.
pub(crate) fn depreciate_last_month(
    ctx: &PostingCtx<'_>,
    set: &mut MovementSet,
    card: &AssetCard,
    commissioned_on: Date,
    period: Period,
    accrue: bool,
    b: &mut Balances,
) -> Result<()> {
    if accrue && !card.fully_one_off() {
        // The month's depreciation of the parts depreciated monthly.
        accrue_final_month(
            ctx,
            (&ctx.org(), ctx.at()),
            set,
            card,
            FinalMonth {
                period,
                commissioned_on,
                note: "місяць вибуття",
            },
            b,
        )?;
    }
    // Accrues the rest of the cost of the one-off parts (the second half of 50/50, ПКУ пп. 138.3.3,
    // П(С)БО 7 п. 27).
    let rest = if card.accounting_one_off() {
        b.book_value().max_of(Amount::ZERO)
    } else {
        Amount::ZERO
    };
    let tax_rest = if card.tax_one_off() {
        b.tax_book_value().max_of(Amount::ZERO)
    } else {
        Amount::ZERO
    };
    if !(rest.is_zero() && tax_rest.is_zero()) {
        push_accrual(
            set,
            &ctx.chart()?,
            card,
            &depreciation_address(ctx, card, period)?,
            rest,
            tax_rest,
            &format!("Амортизація {} (решта вартості при вибутті)", card.title()),
        );
        b.accumulated += rest;
        b.tax_accumulated += tax_rest;
    }
    Ok(())
}
