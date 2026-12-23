//! Step `production.checks` (32): prerequisites and diagnostics of the production closing.

use crate::rules::notices::ProductionNotice;
use engine::notice::Notice;
use std::collections::{BTreeMap, BTreeSet};

use engine::prelude::*;
use engine::typed::RegisterRecord;

use super::{level_codes_from, money, step};
use crate::domain::calc::Sub;
use crate::model::divisions::WipMethod;
use crate::queries::month_data::{MonthData, module_documents};
use crate::registers::{IssueRecord, OutputRecord, ReleaseKind};

/// Step 32: prerequisites of the production closing.
pub struct ProductionChecks;

impl ClosingStep for ProductionChecks {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        step::CHECKS
    }

    fn label(&self) -> &str {
        "Виробництво: перевірка передумов"
    }

    fn order(&self) -> u32 {
        32
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one closing step read top to bottom, kept from before X1"
    )]
    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let read = cx.read();
        let mut out = StepOutcome::default();
        if !engine::closing::applicability::module_runs(&read, crate::model::MODULE, org, period)? {
            return Ok(StepOutcome::skipped());
        }
        for d in module_documents(&read, org, period, DocStatus::Draft)? {
            let title = read
                .document_title(&d.id)?
                .unwrap_or_else(|| d.number.clone());
            out.diagnostics.push(Diagnostic::from(
                Notice::new(
                    ProductionNotice::Drafts,
                    format!("Документ «{title}» не проведено"),
                )
                .cause("Непроведені виробничі документи не потрапляють у калькуляцію собівартості")
                .link(Link::Document { id: d.id }),
            ));
        }
        let data = MonthData::load(&read, org, period, &level_codes_from(1))?;
        let names = read.names();
        if data.ledger.without_division > 0 {
            let msg = format!(
                "Проводок на рахунках 23 / 91 без підрозділу: {}",
                data.ledger.without_division
            );
            let d = match &data.default_division {
                Some(dd) => Diagnostic::from(Notice::new(
                    ProductionNotice::NoDivisionDefault,
                    format!("{msg} — віднесено на типовий підрозділ «{}»", names.get(dd)),
                )),
                None => Diagnostic::from(Notice::new(
                    ProductionNotice::NoDivision,
                    format!(
                        "{msg} — їх закрито як окремий «{}»",
                        crate::model::divisions::NO_DIVISION
                    ),
                )),
            };
            out.diagnostics.push(d);
        }
        // Output without a planned cost.
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for o in &data.outputs {
            if o.kind.is_stock() && o.planned.is_zero() && seen.insert(o.item.clone()) {
                out.diagnostics.push(Diagnostic::from(Notice::new(ProductionNotice::PlannedMissing, format!(
                        "Випуск «{}» без планової собівартості: до закриття місяця він оцінений нулем, закриття оцінить його за фактичною",
                        names.get(&o.item)
                    ))));
            }
        }
        // Defect acts of the shop posted without a planned cost: the level step values them.
        for ((d, p), acts) in &data.defect_acts {
            for a in acts.iter().filter(|a| a.at_closing) {
                let settings = data.settings(d)?;
                out.diagnostics.push(
                    Diagnostic::from(Notice::new(ProductionNotice::DefectAtActual, format!(
                            "Акт про брак {}: «{}» без планової собівартості — брак оцінить закриття підрозділу «{}» за фактичною собівартістю одиниці місяця",
                            a.number,
                            // saturate: a key without a product shows blank
                            p.as_deref().map(|x| names.get(x)).unwrap_or_default(),
                            settings.name
                        )).link(Link::Document { id: a.id })),
                );
            }
        }
        // Order of levels: semis and services flow from lower levels to higher ones.
        let producers = semi_producers(&read, &data)?;
        let mut edges: BTreeSet<(Sub, Sub, String)> = BTreeSet::new();
        for m in read.movements(
            &MovementQuery::new(IssueRecord::CODE, *org)
                .after(MomentBound::start_of_day(period.first_day()))
                .through(MomentBound::end_of_day(period.last_day())),
        )? {
            let i = IssueRecord::from_reg_row(&m.row)?;
            let Some(item) = i.item.map(|x| x.to_string()) else {
                continue;
            };
            let consumer = data.division(&i.division.map(|d| d.to_string()));
            for producer in producers.get(&item).into_iter().flatten() {
                edges.insert((producer.clone(), consumer.clone(), item.clone()));
            }
        }
        for a in &data.aux {
            if a.consumer.1.is_some() {
                edges.insert((a.division.clone(), a.consumer.1.clone(), a.service.clone()));
            }
        }
        for (x, y, item) in edges {
            let (sx, sy) = (data.settings(&x)?, data.settings(&y)?);
            if x == y {
                out.diagnostics.push(Diagnostic::from(Notice::new(ProductionNotice::SelfConsumption, format!(
                        "Підрозділ «{}» споживає власний напівфабрикат «{}»: закриття спершу доводить його собівартість до фактичної, потім закриває продукти, що його споживають. Взаємне споживання (напівфабрикат із продукції, до якої він входить) не підтримується",
                        sx.name,
                        names.get(&item)
                    ))));
            } else if sx.closing_level >= sy.closing_level {
                out.diagnostics.push(
                    Diagnostic::from(Notice::new(ProductionNotice::LevelOrder, format!(
                            "Підрозділ «{}» (рівень {}) отримує «{}» від «{}» (рівень {}). Встановіть рівень «{}» менший за {}",
                            sy.name,
                            sy.closing_level,
                            names.get(&item),
                            sx.name,
                            sx.closing_level,
                            sx.name,
                            sy.closing_level
                        )).cause("Підрозділ-постачальник має закриватися раніше за споживача: собівартість напівфабрикатів і послуг має бути остаточною до закриття споживача")),
                );
            }
        }
        // Checks each division for missing WIP counts, costs without output and overhead without a
        // base.
        for (d, s) in data.all_settings() {
            let costed = data.costed_products(d);
            let with_output = data.output_products(d);
            let has_costs = data
                .ledger
                .bal23
                .iter()
                .any(|((div, _, _), a)| div == d && !a.is_zero());
            if s.wip_method != WipMethod::None && has_costs && !data.wip_counts.contains_key(d) {
                out.diagnostics.push(Diagnostic::from(Notice::new(
                    ProductionNotice::WipCountMissing,
                    format!(
                        "{}: метод оцінки НЗВ потребує інвентаризації, а опису за місяць немає",
                        s.name
                    ),
                )));
            }
            for p in &costed {
                if !with_output.contains(p) {
                    out.diagnostics.push(Diagnostic::from(Notice::new(ProductionNotice::CostsWithoutOutput, format!(
                            "{}: на «{}» є витрати місяця, але випуску немає — витрати залишаться в незавершеному виробництві",
                            s.name,
                            names.get(p)
                        ))));
                }
            }
            let overhead: Amount = data
                .ledger
                .bal91
                .iter()
                .filter(|((div, _), _)| div == d)
                .map(|(_, a)| *a)
                .sum();
            if !overhead.is_zero() && costed.is_empty() && with_output.is_empty() {
                out.diagnostics.push(Diagnostic::from(Notice::new(ProductionNotice::OverheadWithoutDivisionProducts, format!(
                        "{}: загальновиробничі витрати {} без продукції і прямих витрат підрозділу — їх буде віднесено на собівартість реалізації",
                        s.name,
                        money(overhead)
                    ))));
            }
        }
        if out.diagnostics.is_empty() {
            out.diagnostics.push(Diagnostic::from(Notice::new(
                ProductionNotice::Ready,
                format!("Виробничі документи за {} перевірено", period.label_ua()),
            )));
        }
        Ok(out)
    }
}

/// The divisions that produce each semi-finished product (from the month's output, otherwise from
/// any earlier output).
fn semi_producers(ctx: &ReadCtx<'_>, data: &MonthData) -> Result<BTreeMap<String, BTreeSet<Sub>>> {
    let mut out: BTreeMap<String, BTreeSet<Sub>> = BTreeMap::new();
    for o in &data.outputs {
        if o.kind == ReleaseKind::Semi {
            out.entry(o.item.clone())
                .or_default()
                .insert(o.division.clone());
        }
    }
    for m in ctx.movements(&MovementQuery::new(OutputRecord::CODE, data.org).through(
        MomentBound::Before(Moment::start_of(data.period.first_day())),
    ))? {
        let o = OutputRecord::from_reg_row(&m.row)?;
        if o.kind == Some(ReleaseKind::Semi)
            && let Some(item) = o.item.map(|i| i.to_string())
            && !out.contains_key(&item)
        {
            out.entry(item)
                .or_default()
                .insert(data.division(&o.division.map(|d| d.to_string())));
        }
    }
    Ok(out)
}
