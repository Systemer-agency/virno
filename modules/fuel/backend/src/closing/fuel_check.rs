//! The closing step `fuel.check` «Подорожні листи і залишки в баках»: before the cost of the month
//! (order 29, the step `inventory.costing_check` is 30), it compares every posted waybill of the
//! month with what the program would compute for it now.
//!
//! A back-dated waybill, a back-dated norm order or an unposted refuelling make the chain of a
//! vehicle inconsistent (documents are not blocked). The fix of every finding is «Перепровести
//! подорожні листи» (`fuel.waybill.repost`) from the date of the first waybill.

use engine::closing::StepKind;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::TypedRow;
use engine::{Gate, RuleScope};

use crate::documents::waybill::repost::recomputed;
use crate::documents::waybill::{self, DOC_TYPE, WaybillHeader};
use crate::domain::norms;
use crate::queries::waybills::posted_waybills;
use crate::rules::notices::FuelNotice;

engine::closing_step_kind!(
    /// The closing step «Подорожні листи і залишки в баках».
    pub FuelCheckStep = "fuel.check"
);

pub const STEP: &str = FuelCheckStep::CODE;

pub struct FuelCheck;

impl ClosingStep for FuelCheck {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        STEP
    }

    fn label(&self) -> &str {
        "Подорожні листи і залишки в баках"
    }

    fn order(&self) -> u32 {
        29
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        // The rules of the module for the documents of the month (`fuel.tank_bounds`,
        // `fuel.register_matches_ledger`): a business rule that the commit only recorded (a refuel
        // by a document of another module) stops the closing here.
        let rules = cx.check_rules(org, period, &RuleScope::area("fuel"), Gate::Close)?;
        let read = cx.read();
        let mut out = StepOutcome::default();
        out.diagnostics.extend(rules);
        let waybills = posted_waybills(
            &read,
            org,
            period.first_day(),
            Some(period.last_day()),
            None,
        )?;
        let vat_payer = read.is_vat_payer(org, period.last_day())?;
        for w in &waybills {
            let (stored, fresh) = recomputed(&read, w)?;
            let link = Link::Document { id: w.id };
            if stored.fuel_out != fresh.fuel_out || stored.refuel_qty != fresh.refuel_qty {
                // saturate: a blank quantity shows zero litres
                let q = |v: Option<Qty>| norms::litres(v.unwrap_or(Qty::ZERO));
                out.diagnostics.push(
                    Diagnostic::from(
                        Notice::new(
                        FuelNotice::TankMismatch,
                        format!(
                            "Подорожній лист {} від {}: залишок при виїзді {} л і заправлено {} л, а за обліком — {} л і {} л",
                            w.number,
                            kernel::format_date_ua(w.date),
                            q(stored.fuel_out),
                            q(stored.refuel_qty),
                            q(fresh.fuel_out),
                            q(fresh.refuel_qty)
                        ),
                    )
                    .cause("Після проведення листа заднім числом введено інший лист, заправку чи списання з цього бака")
                    .link(link.clone()),
                    ),
                );
            } else if stored.norm_differs(&fresh) {
                // saturate: a blank quantity shows zero litres
                let q = |v: Option<Qty>| norms::litres(v.unwrap_or(Qty::ZERO));
                out.diagnostics.push(
                    Diagnostic::from(
                        Notice::new(
                        FuelNotice::NormChanged,
                        format!(
                            "Подорожній лист {} від {}: норма {} л розрахована не за чинним наказом (зараз — {} л)",
                            w.number,
                            kernel::format_date_ua(w.date),
                            q(stored.norm_qty),
                            q(fresh.norm_qty)
                        ),
                    )
                    .cause("Наказ про норми витрат палива проведено або змінено заднім числом")
                    .link(link.clone()),
                    ),
                );
            }
            let f = WaybillHeader::F;
            let c = waybill::compute(&read, w)?;
            if let (Some(o), Some((prev_in, prev))) =
                (w.header.read(f.odometer_out)?, &c.odometer_prev)
            {
                if o < *prev_in {
                    out.diagnostics.push(
                        Diagnostic::from(
                            Notice::new(
                            FuelNotice::OdometerBack,
                            format!(
                                "Подорожній лист {}: показник при виїзді {} менший, ніж при поверненні в попередньому листі{} ({})",
                                w.number,
                                norms::plain(o),
                                // saturate: no previous waybill: no number in the text
                                prev.as_ref().map(|p| format!(" {}", p.number)).unwrap_or_default(),
                                norms::plain(*prev_in)
                            ),
                        )
                        .cause("Лист заднім числом вставлено в ланцюжок показників одометра")
                        .link(link.clone()),
                        ),
                    );
                } else if o > *prev_in {
                    out.diagnostics.push(Diagnostic::from(
                        Notice::new(
                            FuelNotice::OdometerGap,
                            format!(
                                "Подорожній лист {}: пробіг {} км між листами не облікований",
                                w.number,
                                norms::plain(prev_in.distance_to(o))
                            ),
                        )
                        .cause("Немає подорожнього листа на частину пробігу")
                        .link(link.clone()),
                    ));
                }
            }
            // saturate: a blank over-norm quantity means nothing above the norm
            let over = w.header.read(f.over_norm_qty)?.unwrap_or(Qty::ZERO);
            if vat_payer && waybill::validate::over_norm_without_vat(w, over)? {
                out.diagnostics.push(Diagnostic::from(
                    Notice::new(
                        FuelNotice::OverNormNoVatClosing,
                        format!(
                            "Подорожній лист {}: перевитрата {} л без ПЗ з ПДВ (п. 198.5 ПКУ)",
                            w.number,
                            norms::litres(over)
                        ),
                    )
                    .cause("Бухгалтер зняв позначку «Нараховувати ПЗ з ПДВ»")
                    .link(link),
                ));
            }
        }
        let drafts = read.all_documents(&DocFilter {
            org: Some(*org),
            types: Some(vec![DOC_TYPE.into()]),
            from: Some(period.first_day()),
            to: Some(period.last_day()),
            status: Some(DocStatus::Draft),
            include_deleted: Some(false),
            ascending: true,
            ..Default::default()
        })?;
        for d in drafts {
            out.diagnostics.push(Diagnostic::from(
                Notice::new(
                    FuelNotice::Unposted,
                    format!(
                        "Подорожній лист {} від {} не проведено",
                        d.number,
                        kernel::format_date_ua(d.date)
                    ),
                )
                .cause("Пальне за цим листом не списано, залишок у баку завищено")
                .link(Link::Document { id: d.id }),
            ));
        }
        Ok(out)
    }
}
