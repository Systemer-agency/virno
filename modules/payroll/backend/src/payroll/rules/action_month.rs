//! `payroll.esv_base_by_action_month` (hand-written): the ESV base of vacation pay, sick pay and a
//! civil-law fee belongs to the months they are accrued for (Закон № 2464-VI ст. 7 ч. 1 п. 1: the
//! base is the wage accrued for the month; vacation pay «розподіляється на місяці, до яких вона
//! належить», Інструкція № 449 розд. III п. 2 пп. 4 **(unverified)**; a back-dated wage belongs to
//! the month of the document).
//!
//! It checks a document that charges ESV (the monthly payroll, a civil-law act). For every (person,
//! month of action) the document touches, the person's ESV base charged by all documents up to and
//! including this one lies between:
//! * from below, the ESV-able accruals of that month of action (by the accrual's ESV base month,
//!   `esvPeriod`) in the documents charged by then, capped at the maximum base; and
//! * from above, the larger of those accruals and the month's minimum wage (the top-up to the
//!   minimum), capped at the maximum base.
//!
//! An August base booked into July lies above July's accruals and below August's. The monthly
//! payroll of their month charges the accruals of that month's separate documents (vacation pay,
//! the first half), so they count from a payroll no earlier than their month. A specialist of a Дія
//! Сіті resident in a month under the preferential regime has the minimum contribution
//! (`payroll.diia_city_conditions_monthly`), so the rule does not check that specialist.
//!
//! `Cm·Bug`: the calculation splits the base this way, and the public API cannot produce a
//! violation (a Rust test covers the violation case).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use engine::prelude::*;
use engine::typed::AnyDocRef;
use engine::{Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome};
use engine::{RecorderData, RuleMeta};
use serde_json::json;

use crate::domain::text::fmt_amount;
use crate::hr::Employee;
use crate::payroll::calc::ACCRUAL_DOC;
use crate::payroll::documents::gph_act::GPH_ACT;
use crate::payroll::model::catalogs::accrual_kind::Kinds;
use crate::payroll::model::rates::{self, Rates};
use crate::payroll::registers::ledger_rules::signed_value;
use crate::payroll::registers::payroll_accruals::{
    ACCRUALS, AccrualFact, employee_action_facts, month_facts,
};
use crate::payroll::registers::payroll_taxes::{TAXES, TaxFact, TaxMove, employee_esv_facts, tax};
use crate::payroll::rules::SINCE;

/// Code of the rule.
pub const ESV_BASE_BY_ACTION_MONTH: &str = "payroll.esv_base_by_action_month";

/// The documents that charge the ESV.
const CHARGING: &[&str] = &[ACCRUAL_DOC, GPH_ACT];

/// `payroll.esv_base_by_action_month`.
pub struct EsvBaseByActionMonth;

impl Invariant for EsvBaseByActionMonth {
    fn code(&self) -> &str {
        ESV_BASE_BY_ACTION_MONTH
    }

    fn label(&self) -> &str {
        "База ЄСВ належить до місяців, за які нараховано дохід"
    }

    fn norm(&self) -> &str {
        "Закон № 2464-VI ст. 7 ч. 1 п. 1 (база — зарплата, нарахована за місяць), ст. 8 ч. 5 абз. 2 (мінімальна база), ст. 1 ч. 1 п. 4 (максимальна); Інструкція № 449 розд. III п. 2 пп. 4 (відпускні — за місяцями, до яких належать; перевірити)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("Закон № 2464-VI", "ст. 7 ч. 1 п. 1", 2026, 11, 1))
            .also(Basis::new(
                "Інструкція № 449 (наказ Мінфіну від 20.04.2015 № 449)",
                "розд. III п. 2 пп. 4 (норму ще звіряємо)",
            ))
            .area("payroll")
            .level(Level::L2)
            // The calculation splits the base by month of action; the findings on every accounting
            // scenario and the 5 demo templates were triaged (run as `Warn` first).
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerRecorder)
            .registers(&[TAXES])
            .legal_paths(CHARGING)
            .violation_test(
                "modules/payroll/backend/tests/it/payroll/rules.rs::an_esv_base_in_another_month_is_rolled_back",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if !CHARGING.contains(&doc.doc_type.as_str()) {
            return Ok(());
        }
        // The (employee, month of action) of the ESV movements of the document.
        let mut touched: BTreeSet<(Id, Period)> = BTreeSet::new();
        for m in doc.movements.iter().filter(|m| m.register == TAXES) {
            if m.row.dim(TaxMove::F.tax.name()) != Some(tax::ESV) {
                continue;
            }
            let (Some(e), Some(a)) = (
                m.row.ref_id(TaxMove::F.employee)?,
                m.row
                    .dim(TaxMove::F.action_period.name())
                    // saturate: the month of action of an ESV movement is a dimension the posting wrote: a value that is not a period skips the movement
                    .and_then(|s| s.parse::<Period>().ok()),
            ) else {
                continue;
            };
            touched.insert((e, a));
        }
        if touched.is_empty() {
            return Ok(());
        }
        let Some(d) = ctx.read.document_opt(&doc.id)? else {
            return Ok(());
        };
        let through = MomentBound::end_of_day(d.date);
        let doc_month = Period::of(d.date);
        let kinds = Kinds::load(&ctx.read)?;
        let records = Employee::list(&ctx.read, &doc.org)?;
        let person_of: HashMap<Id, String> =
            records.iter().map(|e| (e.id, e.person_key())).collect();
        // The documents counted: charged by then (a monthly payroll, an act; a separate document of
        // a month up to the month of this one, charged by the payroll of its month).
        let mut types: HashMap<Id, (String, Period)> = HashMap::new();
        let mut type_of = |id: &Id| -> Result<(String, Period)> {
            if let Some(v) = types.get(id) {
                return Ok(v.clone());
            }
            let v = ctx
                .read
                .document_opt(id)?
                // saturate: a movement whose document is gone (deleted from the books) has no type and counts in its own month
                .map_or((String::new(), doc_month), |x| {
                    (x.doc_type.clone(), Period::of(x.date))
                });
            types.insert(*id, v.clone());
            Ok(v)
        };
        let person_months: BTreeSet<(String, Period)> = touched
            .iter()
            .filter_map(|(e, a)| person_of.get(e).map(|p| (p.clone(), *a)))
            .collect();
        // Reads only the accruals and ESV of the (person, month of action) pairs, by their month
        // keys, not the organization's whole history (the same parts as `calc::esv::esv_prev`): the
        // accruals of ESV kinds for the month of action; the accruals dated in that month whose ESV
        // month is set to it (`esvPeriod`, the month of their document's date); and the records'
        // ESV for the month of action.
        let nobody = None;
        let esv_kinds = kinds.ids_where(|k| k.esv);
        let mut dated: HashMap<Period, std::rc::Rc<Vec<AccrualFact>>> = HashMap::new();
        let mut facts: Vec<AccrualFact> = Vec::new();
        let mut taxes: Vec<TaxFact> = Vec::new();
        for (person, month) in &person_months {
            let in_month = match dated.get(month) {
                Some(v) => v.clone(),
                None => {
                    let v = month_facts(&ctx.read, &doc.org, *month, through, nobody)?;
                    dated.insert(*month, v.clone());
                    v
                }
            };
            // Each part keeps the facts whose ESV month is this month (as `esv_prev`), so a fact
            // belongs to one pair: a retro row for February dated in March is among the facts of
            // the March dates but belongs to February's pair.
            for e in records.iter().filter(|e| &e.person_key() == person) {
                facts.extend(
                    employee_action_facts(
                        &ctx.read,
                        &doc.org,
                        e.reference(),
                        *month,
                        &esv_kinds,
                        through,
                        nobody,
                    )?
                    .into_iter()
                    .filter(|f| f.esv_period() == *month),
                );
                facts.extend(
                    in_month
                        .iter()
                        .filter(|f| {
                            f.employee == e.id && f.action != *month && f.esv_period() == *month
                        })
                        .cloned(),
                );
                // The ESV of the other documents; the movements of this one as the check sees them
                // (below).
                taxes.extend(employee_esv_facts(
                    &ctx.read,
                    &doc.org,
                    e.reference(),
                    *month,
                    through,
                    Some(AnyDocRef(doc.id)),
                )?);
            }
        }
        let mut accrued: BTreeMap<(String, Period), Amount> = BTreeMap::new();
        for f in &facts {
            let Some(p) = person_of.get(&f.employee) else {
                continue;
            };
            let key = (p.clone(), f.esv_period());
            if !person_months.contains(&key) || !kinds.get(&f.kind).is_some_and(|k| k.esv) {
                continue;
            }
            let (t, month) = type_of(&f.recorder)?;
            if !CHARGING.contains(&t.as_str()) && month > doc_month {
                continue;
            }
            *accrued.entry(key).or_default() += f.amount;
        }
        let mut base: BTreeMap<(String, Period), Amount> = BTreeMap::new();
        for t in taxes.iter().filter(|t| t.tax == tax::ESV) {
            if let Some(p) = person_of.get(&t.employee) {
                let key = (p.clone(), t.action);
                if person_months.contains(&key) {
                    *base.entry(key).or_default() += t.base;
                }
            }
        }
        for m in doc.movements.iter().filter(|m| m.register == TAXES) {
            if m.row.dim(TaxMove::F.tax.name()) != Some(tax::ESV) {
                continue;
            }
            let (Some(e), Some(a)) = (
                m.row.ref_id(TaxMove::F.employee)?,
                m.row
                    .dim(TaxMove::F.action_period.name())
                    // saturate: the month of action of an ESV movement is a dimension the posting wrote: a value that is not a period skips the movement
                    .and_then(|s| s.parse::<Period>().ok()),
            ) else {
                continue;
            };
            if let Some(p) = person_of.get(&e) {
                *base.entry((p.clone(), a)).or_default() += Amount::new(signed_value(m, "base")?);
            }
        }
        for (person, month) in person_months {
            let rates = Rates::of_month(&ctx.read, &doc.org, month)?;
            let diia = rates.diia_pdfo_rate.is_some()
                && records.iter().any(|e| {
                    e.person_key() == person && crate::payroll::queries::diia::is_specialist(e)
                });
            if diia {
                continue;
            }
            let key = (person.clone(), month);
            // saturate: a person and month without accruals: 0 accrued
            let acc = accrued.get(&key).copied().unwrap_or_default();
            // saturate: a person and month without an ESV base: a base of 0
            let eff = base.get(&key).copied().unwrap_or_default();
            let min_wage = rates::min_wage(&ctx.read, month.first_day())?;
            let upper = acc.max_of(min_wage);
            let (bound, shown, excess) = if acc.is_positive() && !eff.is_positive() {
                ("не нараховано, хоча нараховано дохід", acc, acc)
            } else if !acc.is_positive() && eff.is_positive() {
                ("нараховано без доходу цього місяця", Amount::ZERO, eff)
            } else if acc.is_positive() && eff > upper {
                (
                    "більша за нарахований дохід (з доплатою до мінімальної бази)",
                    upper,
                    eff - upper,
                )
            } else {
                continue;
            };
            let who = records
                .iter()
                .find(|e| e.person_key() == person)
                .map(|e| e.name.clone())
                // saturate: the person's name in the message is empty if no record of the
                // organization has that person
                .unwrap_or_default();
            out.push(
                Finding::new(format!(
                    "{who}: база ЄСВ за {} — {} грн {bound} ({} грн)",
                    month.label_ua(),
                    fmt_amount(eff),
                    fmt_amount(shown),
                ))
                .document(doc.id)
                .key(json!({"person": person, "month": month}))
                .magnitude(excess.decimal())
                .cause("Базу ЄСВ віднесено не до місяця, за який нараховано дохід (відпускні, лікарняні, перерахунок)")
                .fix("Повідомте про помилку програми (Ctrl+Shift+B); перерахуйте зарплату за місяць")
                .details(json!({
                    "register": TAXES,
                    "accruals": ACCRUALS,
                    "person": person,
                    "month": month,
                    "base": eff,
                    "accrued": acc,
                    "upper": upper,
                })),
            );
        }
        Ok(())
    }
}
