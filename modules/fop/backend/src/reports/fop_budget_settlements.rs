//! «Стан розрахунків з бюджетом (ЄП, ВЗ, ЄСВ)» `fop.budget_settlements`: the taxes of the payer
//! on 641 / 642 / 651 by the subconto `tax`.

use engine::core_catalogs::TaxData;
use engine::prelude::*;
use engine::report::{Params, params_object, period_params, period_subtitle, std_params};
use engine::typed::{ReportRow as TypedRow, ReportRowValues};

use super::{account_card_params, nz, typed_row};
use crate::model::taxes::FopTax;
use crate::model::visibility::for_single_tax;

/// A tax of the payer: the debt at the start and the end, the accrued and the paid.
#[derive(TypedRow, Debug, Clone, Default, PartialEq)]
struct SettlementRow {
    #[column(label = "Податок, збір")]
    tax: Option<String>,
    #[column(label = "Рахунок")]
    account: Option<String>,
    #[column(label = "Код бюджетної класифікації")]
    budget_code: Option<String>,
    #[column(label = "Заборгованість на початок, грн")]
    open: Option<Amount>,
    #[column(label = "Нараховано, грн")]
    accrued: Option<Amount>,
    #[column(label = "Сплачено, грн")]
    paid: Option<Amount>,
    #[column(label = "Заборгованість на кінець, грн")]
    close: Option<Amount>,
}

/// Report code.
pub const CODE: &str = "fop.budget_settlements";

/// «Стан розрахунків з бюджетом»: taxes of the payer on 641/642/651 by the subconto `tax`.
pub struct BudgetSettlements;

impl Report for BudgetSettlements {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(CODE, "Стан розрахунків з бюджетом (ЄП, ВЗ, ЄСВ)").params(period_params())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = params_object(params)?;
        let org = Params(&p).org()?;
        let (from, to) = Params(&p).range()?;
        let mut r = ReportResult::new(
            "Стан розрахунків з бюджетом",
            period_subtitle(from, to),
            SettlementRow::columns(),
        );
        let f = SettlementRow::F;
        let mut tot = [Amount::ZERO; 4];
        for t in FopTax::ALL {
            let Some(tax) = t.find(ctx)? else {
                continue;
            };
            let data = tax.data_draft::<TaxData>().strict()?;
            let account = data
                .account
                .as_ref()
                .map(|a| a.code().to_string())
                // saturate: a blank account of a card shows blank
                .unwrap_or_default();
            let q = AccountQuery::new(&account).sub(0, tax.id);
            // liability: credit balance (Кт − Дт)
            let open = -ctx.account_net(&org, &q, MomentBound::start_of_day(from))?;
            let close = -ctx.account_net(&org, &q, MomentBound::end_of_day(to))?;
            let mut accrued = Amount::ZERO;
            let mut paid = Amount::ZERO;
            for t in ctx.account_turnovers(&org, &q, from, to)? {
                accrued += t.cr;
                paid += t.dr;
            }
            if open.is_zero() && close.is_zero() && accrued.is_zero() && paid.is_zero() {
                continue;
            }
            tot[0] += open;
            tot[1] += accrued;
            tot[2] += paid;
            tot[3] += close;
            let line = SettlementRow {
                tax: Some(tax.name.clone()),
                account: Some(account),
                // saturate: a blank budget code of a card shows blank
                budget_code: Some(data.budget_code.clone().unwrap_or_default()),
                open: nz(open),
                accrued: nz(accrued),
                paid: nz(paid),
                close: nz(close),
            };
            r.rows.push(typed_row(0, &line).drill_cells(
                &[
                    f.open.name(),
                    f.accrued.name(),
                    f.paid.name(),
                    f.close.name(),
                ],
                &Drill::report(
                    "account_card",
                    std_params(
                        &org,
                        from,
                        to,
                        account_card_params(&engine::core_catalogs::settlement_of(&tax)?),
                    ),
                ),
            ));
        }
        r.totals = typed_row(
            0,
            &SettlementRow {
                open: Some(tot[0]),
                accrued: Some(tot[1]),
                paid: Some(tot[2]),
                close: Some(tot[3]),
                ..Default::default()
            },
        )
        .cells;
        Ok(r)
    }
}

/// Where the report appears in the menu, in order. Registered with the report as `Menu::place`: the
/// metadata do not place the type.
pub(crate) fn placements() -> [Placement; 1] {
    [Placement::new("main", "reports", 62)
        .label("Розрахунки з бюджетом")
        .visible(for_single_tax())]
}
