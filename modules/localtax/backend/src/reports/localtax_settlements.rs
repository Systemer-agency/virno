//! «Розрахунки з бюджетом за місцевими податками» `localtax.settlements`: the debt to the budget
//! by tax and community for a period — the register `localtax.settlements`.

use engine::accounting::reports::PeriodParams;
use engine::prelude::*;
use engine::report::{ColumnKey, period_subtitle};
use engine::typed::{FieldSet, ReportParams};

use super::place;
use crate::registers::localtax_settlements::{self as settlements, LocalTaxSettlement};

const TAX: ColumnKey<String> = ColumnKey::flow("tax");
const COMMUNITY: ColumnKey<String> = ColumnKey::flow("community");
// The debts are states, shown at zero too.
const OPEN_DEBT: ColumnKey<Amount> = ColumnKey::state("openDebt");
const ACCRUED: ColumnKey<Amount> = ColumnKey::flow("accrued");
const PAID: ColumnKey<Amount> = ColumnKey::flow("paid");
const CLOSE_DEBT: ColumnKey<Amount> = ColumnKey::state("closeDebt");

pub const SETTLEMENTS: &str = "localtax.settlements";

pub struct Settlements;

impl Report for Settlements {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(SETTLEMENTS, "Розрахунки з бюджетом за місцевими податками")
            .params(PeriodParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = PeriodParams::from_params(params)?;
        let (org, (from, to)) = (p.org(), p.range()?);
        let mut r = ReportResult::new(
            "Розрахунки з бюджетом за місцевими податками",
            period_subtitle(from, to),
            vec![
                TAX.column("Податок"),
                COMMUNITY.column("Громада"),
                OPEN_DEBT.column("Борг на початок"),
                ACCRUED.column("Нараховано"),
                PAID.column("Сплачено"),
                CLOSE_DEBT.column("Борг на кінець"),
            ],
        );
        let f = LocalTaxSettlement::F;
        let (tax_dim, community_dim, amount) = (f.tax.name(), f.community.name(), f.amount.name());
        let group = [tax_dim, community_dim];
        let open = ctx.balance(
            settlements::REGISTER,
            &org,
            MomentBound::start_of_day(from),
            &DimFilter::new(),
            &group,
        )?;
        let turns = ctx.turnovers(
            settlements::REGISTER,
            &org,
            from,
            to,
            &DimFilter::new(),
            &group,
            Periodicity::None,
        )?;
        let mut keys: Vec<(Option<String>, Option<String>)> = open
            .iter()
            .map(|o| {
                (
                    o.dim(tax_dim).map(str::to_string),
                    o.dim(community_dim).map(str::to_string),
                )
            })
            .chain(turns.iter().map(|t| {
                (
                    t.dim(tax_dim).map(str::to_string),
                    t.dim(community_dim).map(str::to_string),
                )
            }))
            .collect();
        keys.sort();
        keys.dedup();
        let names = |id: &Option<String>| -> Result<String> {
            Ok(
                match engine::stored_id(id.as_deref(), "вимір регістра розрахунків")?
                {
                    Some(i) => ctx
                        .catalog_item_opt(&i)?
                        .map(|c| c.name)
                        // saturate: a card without a name is shown blank
                        .unwrap_or_default(),
                    None => String::new(),
                },
            )
        };
        let mut totals = [Amount::ZERO; 4];
        for (tax, community) in &keys {
            // No row for the key means no balance or turnover for it (a declared resource is read
            // with `?`: a name the register does not have is an error).
            let o = match open.iter().find(|x| {
                x.dim(tax_dim) == tax.as_deref() && x.dim(community_dim) == community.as_deref()
            }) {
                Some(x) => x.amount(amount)?,
                None => Amount::ZERO,
            };
            let t = turns.iter().find(|x| {
                x.dim(tax_dim) == tax.as_deref() && x.dim(community_dim) == community.as_deref()
            });
            let (accrued, paid) = match t {
                Some(x) => (x.receipt.amount(amount)?, x.expense.amount(amount)?),
                None => (Amount::ZERO, Amount::ZERO),
            };
            let close = o + accrued - paid;
            r.rows.push(
                ReportRow::new(0)
                    .put(&TAX, &names(tax)?)
                    .put(&COMMUNITY, &names(community)?)
                    .put(&OPEN_DEBT, &o)
                    .put(&ACCRUED, &accrued)
                    .put(&PAID, &paid)
                    .put(&CLOSE_DEBT, &close),
            );
            for (i, v) in [o, accrued, paid, close].iter().enumerate() {
                totals[i] += *v;
            }
        }
        for (k, v) in [OPEN_DEBT.key(), ACCRUED.key(), PAID.key(), CLOSE_DEBT.key()]
            .iter()
            .zip(totals)
        {
            r.totals.put(k, v);
        }
        Ok(r)
    }
}

/// Where the report appears in the menu, in order. Registered with the report as `Menu::place`: the
/// metadata do not place the type.
pub(crate) fn placements() -> [Placement; 1] {
    [place(40)]
}
