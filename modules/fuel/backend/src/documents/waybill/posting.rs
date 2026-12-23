//! The posting of «Подорожній лист» (П(С)БО 9 п. 16 — at cost by FIFO or the average of the
//! tank, through the costing requests of the core):
//!
//! * refuel rows — transfers into the tank: Dt 203 [fuel, tank] Ct 203 [fuel, source];
//! * within the norm — Dt 23 / 91 / 92 / 93 [expense item; division; product] Ct 203 [tank];
//! * above the norm by the decision of the waybill: unjustified — Dt 949 (policy) [«Перевитрата
//!   палива понад норми»] Ct 203 and the VAT of a conditional supply (п. 198.5 «г» ПКУ,
//!   [`crate::calculators::fuel_conditional`]); justified by an order — the expense account of
//!   the waybill; charged to the driver — Dt 947 [«Нестачі»] Ct 203 (VAT by the flag) and Dt 375
//!   Ct 716;
//! * the turnover registers `fuel.vehicle_work` (km, t·km, hours) and `fuel.vehicle_fuel` (litres by the
//!   norm, the fact, above the norm, the saving).

use engine::acc;
use engine::core_catalogs::IncomeItem;
use engine::kinds::{Counterparty, ExpenseItem, Item, Warehouse};
use engine::prelude::*;
use engine::typed::{Account, Kind, Ref, RegisterRecord, TypedRow};
use kernel::count::line_no;

use super::calc::compute;
use super::meta::{OverNormReason, T, WaybillHeader};
use crate::calculators::fuel_conditional as conditional;
use crate::domain::consumption;
use crate::model::OVER_NORM_EXPENSE;
use crate::registers::{VehicleFuelRecord, VehicleWorkRecord};

/// The decision on the consumption above the norm with its fields: the posting reads the header
/// as one value and handles every decision (no `_ =>`).
enum OverNorm {
    /// Not justified: other expenses (the account of the policy), the VAT of a conditional
    /// supply by the flag.
    Unjustified,
    /// Justified by an order: the expense account of the waybill, no VAT.
    Justified,
    /// Charged to the driver: 947 and the recovery from the culpable person (375 / 716).
    Driver {
        culpable: Option<Ref<Counterparty>>,
        recovery: Option<Amount>,
    },
}

impl OverNorm {
    fn of(doc: &Document) -> Result<OverNorm> {
        let f = WaybillHeader::F;
        Ok(
            // saturate: a blank reason for the fuel above the norm means the default of the field,
            // unjustified (an expense not counted)
            match doc.header.read(f.over_norm_reason)?.unwrap_or_default() {
                OverNormReason::Unjustified => OverNorm::Unjustified,
                OverNormReason::Justified => OverNorm::Justified,
                OverNormReason::Driver => OverNorm::Driver {
                    culpable: doc.header.read(f.culpable_person)?,
                    recovery: doc.header.read(f.recovery_amount)?,
                },
            },
        )
    }
}

/// The movements of a waybill (`DocumentType::post`).
pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let f = WaybillHeader::F;
    let c = compute(ctx, doc)?;
    let vehicle = doc.header.read_req(f.vehicle)?;
    let driver = doc.header.read_req(f.driver)?;
    let (Some(tank), Some(fuel)) = (c.tank, c.fuel) else {
        return Err(Error::field(
            f.vehicle.name(),
            "Не вказано бак або пальне ТЗ",
        ));
    };
    let chart = ctx.chart()?;
    let stock = engine::stock::StockAccounts::for_posting(ctx)?;
    let stock_account = stock.of(ctx, &fuel.id())?;
    let tank_name = ctx.repr(&tank.id().to_string())?;
    let mut set = MovementSet::new();
    let refuels = doc.table(T.refuels)?;
    for (i, row) in refuels.iter().enumerate() {
        let source = row.source;
        set.cost(
            CostingRequest::of_stock(
                source,
                fuel,
                row.qty,
                Account::parse(&stock_account, &ctx.chart()?)?,
            )
            .cr_account(&stock_account)
            .dr_by_kind(
                &chart,
                [(Item::CODE, fuel.id()), (Warehouse::CODE, tank.id())],
            )
            .transfer_to(tank.id())
            .content(format!(
                "Заправка, подорожній лист {}: {} → {}",
                doc.number,
                ctx.repr(&source.id().to_string())?,
                tank_name
            ))
            .line(line_no(i)),
        );
    }
    let norm_line = line_no(refuels.len());
    // saturate: the check of the waybill (validate.rs) rejects a blank fuel left for the actual
    // method, so the consumption is known before posting
    let actual = c.actual.unwrap_or(Qty::ZERO);
    let within = consumption::within_norm(actual, c.norm_qty);
    // The cost address of the fuel: its account and its analytics (the item of expenses, the
    // division, the product, the types of the organization).
    let address = doc.header.read_req(f.expense)?;
    let account = address.account.clone();
    if within.is_positive() {
        set.cost(
            CostingRequest::of_stock(tank, fuel, within, account.clone())
                .dr_analytics(&chart, &address.analytics)
                .cr_account(&stock_account)
                .content(format!("Пальне за нормою, подорожній лист {}", doc.number))
                .line(norm_line),
        );
    }
    let charge_vat = doc.header.read(f.conditional_supply)? == Some(true)
        && ctx.is_vat_payer(&doc.org, doc.date)?;
    if c.over.is_positive() {
        let decision = OverNorm::of(doc)?;
        let req = match &decision {
            OverNorm::Justified => CostingRequest::of_stock(tank, fuel, c.over, account.clone())
                .dr_analytics(&chart, &address.analytics)
                .content(format!(
                    "Перевитрата палива понад норму (обґрунтовано), подорожній лист {}",
                    doc.number
                )),
            OverNorm::Driver { .. } => {
                let item = engine::seeding::require_seeded(
                    ctx,
                    ExpenseItem::CODE,
                    ExpenseItem::SHORTAGE.code(),
                )?;
                CostingRequest::of_stock(tank, fuel, c.over, acc::SHORTAGES_AND_SPOILAGE)
                    .dr_by_kind(&chart, [(ExpenseItem::CODE, item)])
                    .content(format!(
                        "Перевитрата палива понад норму за рахунок водія, подорожній лист {}",
                        doc.number
                    ))
            }
            OverNorm::Unjustified => {
                let item = Ref::<ExpenseItem>::new(engine::seeding::require_seeded(
                    ctx,
                    ExpenseItem::CODE,
                    OVER_NORM_EXPENSE.code(),
                )?);
                CostingRequest::of_stock(tank, fuel, c.over, c.policy.over_norm_account.account())
                    .dr_by_kind(&chart, [(ExpenseItem::CODE, item.id())])
                    .content(format!(
                        "Перевитрата палива понад норму, подорожній лист {}",
                        doc.number
                    ))
            }
        }
        .cr_account(&stock_account)
        .line(norm_line + 1);
        // The VAT of a conditional supply (п. 198.5 «г» ПКУ): not on a consumption justified by an
        // order.
        let req = match &decision {
            OverNorm::Unjustified | OverNorm::Driver { .. } if charge_vat => {
                // Takes the rate from the card of the fuel, or the basic rate on the date for a
                // card without one (the one rule `engine::vat::item_rate`, пп. «а» п. 193.1 ПКУ).
                let rates = engine::vat::VatRates::on(ctx, doc.date)?;
                let rate = engine::vat::item_rate_of(ctx, fuel, &rates)?;
                req.with(&conditional::attrs(rate))
            }
            OverNorm::Unjustified | OverNorm::Driver { .. } | OverNorm::Justified => req,
        };
        // An unjustified consumption without a culpable person that goes to 947 «Нестачі і втрати
        // від псування цінностей» also goes to Dt 072 until the culprits are found (Інструкція
        // № 291, субрах. 947 і 072; НП(С)БО 9 п. 27). The one calculator `inventory.off_balance`
        // books it, as for «Списання товарів»; 949 has no such entry.
        let mut req = req;
        if matches!(decision, OverNorm::Unjustified)
            && c.policy.over_norm_account == crate::model::policy::OverNormAccount::Shortages
        {
            req.attrs = Some(engine::stock::with_off_balance(req.attrs.take()));
        }
        set.cost(req);
        if let OverNorm::Driver {
            culpable: Some(person),
            recovery: Some(amount),
        } = decision
            && amount.is_positive()
        {
            let income: Ref<IncomeItem> = doc.header.read_req(f.recovery_income_item)?;
            set.entry(
                acc::entry(
                    acc::DAMAGES_RECEIVABLE.with(person),
                    acc::WRITTEN_OFF_ASSETS_RECOVERED.with(Some(income)),
                    amount,
                )
                .content(format!(
                    "Відшкодування водієм перевитрати палива, подорожній лист {}",
                    doc.number
                )),
            );
        }
    }
    // saturate: blank equipment or heater hours count as none
    let hours = |h: Option<kernel::Hours>| Qty::new(h.unwrap_or_default().value());
    set.movement(
        VehicleWorkRecord {
            vehicle,
            driver,
            // saturate: a blank mileage by the odometer means the mileage of the routes
            km: Qty::new(c.mileage.unwrap_or(c.km).value()),
            tkm: Qty::new(c.tkm.value()),
            equipment_hours: hours(doc.header.read(f.equipment_hours)?),
            heater_hours: hours(doc.header.read(f.heater_hours)?),
        }
        .receipt(),
    );
    set.movement(
        VehicleFuelRecord {
            vehicle,
            driver,
            item: fuel,
            norm_qty: c.norm_qty,
            actual_qty: actual,
            over_norm_qty: c.over,
            economy_qty: c.economy,
        }
        .receipt(),
    );
    Ok(set)
}
