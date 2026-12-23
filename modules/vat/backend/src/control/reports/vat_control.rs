//! Report `vat.control`: the control ratios by contract (first event, tax invoices, 643).

use engine::accounting::reports::PeriodParams;
use engine::prelude::*;
use engine::report::{ColumnKey, period_subtitle, std_params};
use engine::typed::{FieldSet, ReportParams};

use crate::control::queries::ratios::{self as control, key_label};
use crate::invoices::queries::first_event::ContractKey;

pub struct ControlReport;

const CONTRACT: ColumnKey<String> = ColumnKey::flow("contract");
const SHIPMENTS: ColumnKey<Amount> = ColumnKey::flow("shipments");
const PAYMENTS: ColumnKey<Amount> = ColumnKey::flow("payments");
const FIRST_EVENT: ColumnKey<Amount> = ColumnKey::flow("firstEvent");
const ISSUED: ColumnKey<Amount> = ColumnKey::flow("issued");
const DIFFERENCE: ColumnKey<Amount> = ColumnKey::flow("difference");
const DECREASE: ColumnKey<Amount> = ColumnKey::flow("decrease");
const DECREASED: ColumnKey<Amount> = ColumnKey::flow("decreased");
// The balances at the end of the range: states, shown at zero too.
const VAT643: ColumnKey<Amount> = ColumnKey::state("vat643");
// The balance of 643 by «Вид залишку ПДВ»; «не визначено» appears only in an upgraded database.
const VAT643_ADVANCE: ColumnKey<Amount> = ColumnKey::state("vat643Advance");
const VAT643_PENDING: ColumnKey<Amount> = ColumnKey::state("vat643PendingAdjustment");
const VAT643_CONSIGNMENT: ColumnKey<Amount> = ColumnKey::state("vat643Consignment");
const VAT643_UNDEFINED: ColumnKey<Amount> = ColumnKey::state("vat643Undefined");
const AWAITING_BUYER: ColumnKey<Amount> = ColumnKey::state("awaitingBuyer");
const EXPECTED643: ColumnKey<Amount> = ColumnKey::state("expected643");

impl Report for ControlReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            "vat.control",
            "Контроль ПДВ: перша подія і податкові накладні",
        )
        .params(PeriodParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = PeriodParams::from_params(params)?;
        let org = p.org();
        let (from, to) = p.range()?;
        let mut r = ReportResult::new(
            "Контроль ПДВ: перша подія і податкові накладні",
            period_subtitle(from, to),
            vec![
                CONTRACT.column("Контрагент / договір"),
                SHIPMENTS.column("Відвантажено (з ПДВ)"),
                PAYMENTS.column("Оплачено"),
                FIRST_EVENT.column("Перша подія"),
                ISSUED.column("Складено ПН"),
                DIFFERENCE.column("Різниця"),
                DECREASE.column("Зменшення першої події"),
                DECREASED.column("Складено РК (зменшення)"),
                VAT643.column("Сальдо 643"),
                VAT643_ADVANCE.column("643: ПДВ авансу"),
                VAT643_PENDING.column("643: зменшення, що чекає реєстрації РК"),
                VAT643_CONSIGNMENT.column("643: товари в комісіонера"),
                VAT643_UNDEFINED.column("643: не визначено"),
                AWAITING_BUYER.column("РК без реєстрації покупцем"),
                EXPECTED643.column(
                    "Очікуване сальдо 643 (аванси + зменшення без зареєстрованого РК + товари в комісіонера)",
                ),
            ],
        );
        let mut sums = [Amount::ZERO; 14];
        let first = Period::of(from);
        let last = Period::of(to);
        let mut by_key: std::collections::BTreeMap<ContractKey, control::ContractControl> =
            Default::default();
        for period in first.through(last) {
            for c in control::compute(ctx, &org, period)? {
                let e = by_key
                    .entry(c.key)
                    .or_insert_with(|| control::ContractControl {
                        key: c.key,
                        ..Default::default()
                    });
                e.shipments += c.shipments;
                e.payments += c.payments;
                e.required += c.required;
                e.issued += c.issued;
                e.required_decrease += c.required_decrease;
                e.decreased += c.decreased;
                // Balances are taken at the end of the range.
                e.vat643 = c.vat643;
                e.awaiting_buyer = c.awaiting_buyer;
                e.awaiting_registration = c.awaiting_registration;
                e.expected643 = c.expected643;
                e.vat643_kinds = c.vat643_kinds;
                e.expected643_kinds = c.expected643_kinds;
            }
        }
        for c in by_key.values() {
            if *c
                == (control::ContractControl {
                    key: c.key,
                    ..Default::default()
                })
            {
                continue;
            }
            let values = [
                c.shipments,
                c.payments,
                c.required,
                c.issued,
                c.issue_difference(),
                c.required_decrease,
                c.decreased,
                c.vat643,
                c.vat643_kinds[0],
                c.vat643_kinds[1],
                c.vat643_kinds[2],
                c.vat643_kinds[3],
                c.awaiting_buyer,
                c.expected643,
            ];
            for (s, v) in sums.iter_mut().zip(values) {
                *s += v;
            }
            let extra = json!({"counterparty": c.key.counterparty, "contract": c.key.contract});
            let first_event = Drill::report("vat.first_event", std_params(&org, from, to, extra));
            let issued = Drill::report(
                "vat.register_out",
                std_params(&org, from, to, json!({"counterparty": c.key.counterparty})),
            );
            let card = Drill::report(
                "account_card",
                std_params(
                    &org,
                    from,
                    to,
                    json!({"account": engine::acc::TAX_LIABILITIES.code(), "sub1": c.key.counterparty, "sub2": c.key.contract}),
                ),
            );
            let style = if c.is_ok() {
                RowStyle::Normal
            } else {
                RowStyle::Group
            };
            r.rows.push(
                ReportRow::new(0)
                    .style(style)
                    .put(&CONTRACT, &key_label(ctx, c.key)?)
                    .put(&SHIPMENTS, &c.shipments)
                    .put(&PAYMENTS, &c.payments)
                    .put(&FIRST_EVENT, &c.required)
                    .put(&ISSUED, &c.issued)
                    .put(&DIFFERENCE, &c.issue_difference())
                    .put(&DECREASE, &c.required_decrease)
                    .put(&DECREASED, &c.decreased)
                    .put(&VAT643, &c.vat643)
                    .put(&VAT643_ADVANCE, &c.vat643_kinds[0])
                    .put(&VAT643_PENDING, &c.vat643_kinds[1])
                    .put(&VAT643_CONSIGNMENT, &c.vat643_kinds[2])
                    .put(&VAT643_UNDEFINED, &c.vat643_kinds[3])
                    .put(&AWAITING_BUYER, &c.awaiting_buyer)
                    .put(&EXPECTED643, &c.expected643)
                    .drill_cells(
                        &[
                            SHIPMENTS.key(),
                            PAYMENTS.key(),
                            FIRST_EVENT.key(),
                            DECREASE.key(),
                        ],
                        &first_event,
                    )
                    .drill_cells(&[ISSUED.key(), DECREASED.key(), DIFFERENCE.key()], &issued)
                    .drill_cells(
                        &[
                            VAT643.key(),
                            VAT643_ADVANCE.key(),
                            VAT643_PENDING.key(),
                            VAT643_CONSIGNMENT.key(),
                            VAT643_UNDEFINED.key(),
                            EXPECTED643.key(),
                        ],
                        &card,
                    ),
            );
        }
        let amounts = [
            &SHIPMENTS,
            &PAYMENTS,
            &FIRST_EVENT,
            &ISSUED,
            &DIFFERENCE,
            &DECREASE,
            &DECREASED,
            &VAT643,
            &VAT643_ADVANCE,
            &VAT643_PENDING,
            &VAT643_CONSIGNMENT,
            &VAT643_UNDEFINED,
            &AWAITING_BUYER,
            &EXPECTED643,
        ];
        for (key, v) in amounts.iter().zip(sums) {
            r.totals.put(key.key(), v);
        }
        Ok(r)
    }
}
