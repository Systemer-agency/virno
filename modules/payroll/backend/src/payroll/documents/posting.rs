//! Helpers shared by the postings of the module.

/// Seeded catalog item id by code (the core's lookup; `NotFound` when it does not exist).
pub use engine::seeding::require_seeded as seeded;

use engine::analytics::Analytics;
use std::collections::HashMap;

use engine::prelude::*;
use engine::typed::Kind as _;

use crate::payroll::closing::payroll_vacation_reserve::RESERVE_ACCOUNT;
use crate::payroll::model::income_feature::IncomeFeature;

use crate::hr::{WageDims, WagePlaces};
use crate::payroll::calc::AccrualRow;
use crate::payroll::documents::payroll_accrual::PFU_CODE;
use crate::payroll::model::catalogs::accrual_kind::{Kinds, Method};
use crate::payroll::registers::payroll_accruals::AccrualMove;
use crate::payroll::registers::payroll_settlements::push;
use crate::payroll::registers::payroll_taxes::tax::{MILITARY_LEVY_ITEM, PDFO_ITEM};
use crate::payroll::registers::payroll_taxes::{PayrollTax, TaxMove};
use engine::typed::{Ref, RegisterRecord};

/// Values for subconto positions, picked by the subconto kinds of the account.
#[derive(Debug, Clone, Default)]
pub struct SubValues {
    pub employee: Option<Id>,
    pub expense_item: Option<Id>,
    pub counterparty: Option<Id>,
    pub tax: Option<Id>,
    pub bank_account: Option<Id>,
    pub cash_desk: Option<Id>,
    pub cash_flow_item: Option<Id>,
    pub division: Option<Id>,
    pub contract: Option<Id>,
    pub term: Option<Id>,
    /// The values of the R types of the wage address; the values of the kinds above take precedence
    /// over them.
    pub dims: Analytics,
}

impl SubValues {
    /// The values by their kind. When the entry is written, the core puts each into the slot of its
    /// kind on the account of that side, or into the cost object or the set by the rules of the
    /// organization (`engine::analytics::resolve`).
    pub fn analytics(&self) -> Result<Analytics> {
        Ok(Analytics::of(self.pairs())?.over(&self.dims))
    }

    /// The values with the codes of their kinds, in the order of the fields.
    pub fn pairs(&self) -> [(&'static str, Option<Id>); 10] {
        [
            ("employee", self.employee),
            ("expense_item", self.expense_item),
            ("counterparty", self.counterparty),
            ("tax", self.tax),
            ("bank_account", self.bank_account),
            ("cash_desk", self.cash_desk),
            ("cash_flow_item", self.cash_flow_item),
            ("division", self.division),
            ("contract", self.contract),
            ("term", self.term),
        ]
    }
}

/// An entry `Dt dr Ct cr` with the values of its sides by kind: a subconto kind fills its slot now,
/// and a type of R goes to the cost object or the set when the entry is written.
pub fn entry(
    chart: &Chart,
    dr: &str,
    dr_values: &SubValues,
    cr: &str,
    cr_values: &SubValues,
    amount: Amount,
    content: impl Into<String>,
) -> Result<GlEntry> {
    let (dr_account, cr_account) = (
        engine::typed::Account::parse(dr, chart)?,
        engine::typed::Account::parse(cr, chart)?,
    );
    Ok(GlEntry::between(dr_account, cr_account, amount)
        .dr_analytics(chart, &dr_values.analytics()?)
        .cr_analytics(chart, &cr_values.analytics()?)
        .content(content))
}

/// The address of the cell `table/row/field` of `doc` if its value is `amount`. The entry of that
/// amount names the cell (`GlEntry::explains`), so the entries panel opens the explanation of the
/// number the entry took. Returns `None` if there is no such cell or it holds another amount (the
/// entry would name a number it does not show). A damaged value gives the error naming the field.
pub fn cell_of(
    doc: &Document,
    table: &str,
    row: usize,
    field: &str,
    amount: Amount,
) -> Result<Option<String>> {
    let Some(r) = doc.rows(table).get(row) else {
        return Ok(None);
    };
    let Some(value) = r.opt_amount(field)? else {
        return Ok(None);
    };
    Ok((value == amount).then(|| engine::explain::Subject::cell(table, row, field).to_string()))
}

/// The cell (`field`, of value `amount`) in the row of `employee` in the table `table` of `doc`, by
/// [`cell_of`]. It is also `None` when the table has several rows for the employee.
pub fn employee_cell(
    doc: &Document,
    table: &str,
    employee: Id,
    field: &str,
    amount: Amount,
) -> Result<Option<String>> {
    let mut rows = Vec::new();
    for (i, r) in doc.rows(table).iter().enumerate() {
        if r.get_id("employee")? == Some(employee) {
            rows.push(i);
        }
    }
    let [row] = rows[..] else {
        return Ok(None);
    };
    cell_of(doc, table, row, field, amount)
}

/// Names the cell `subject` on the entry (`GlEntry::explains`), when there is one.
pub fn explained(entry: GlEntry, subject: Option<&String>) -> GlEntry {
    match subject {
        Some(s) => entry.explains(s.clone()),
        None => entry,
    }
}

/// Tax register movements for a signed base and amount: one movement if both have the same sign,
/// two otherwise (resources are stored positive, with the sign given by the movement). ЄСВ and the
/// social benefit have no income feature; PDFO and the military levy go by feature
/// ([`part_movements`]).
pub fn tax_movements(
    employee: Id,
    tax: PayrollTax,
    action: Period,
    base: Amount,
    amount: Amount,
) -> Vec<RegMovement> {
    feature_tax_movements(employee, tax, action, None, base, amount)
}

/// [`tax_movements`] of one income feature.
pub fn feature_tax_movements(
    employee: Id,
    tax: PayrollTax,
    action: Period,
    feature: Option<IncomeFeature>,
    base: Amount,
    amount: Amount,
) -> Vec<RegMovement> {
    let mk = |b: Amount, a: Amount| {
        let probe = if a.is_zero() { b } else { a };
        let record = TaxMove {
            employee: Ref::new(employee),
            tax,
            action_period: action,
            income_feature: feature,
            base: b.abs(),
            amount: a.abs(),
        };
        if probe.is_negative() {
            record.expense()
        } else {
            record.receipt()
        }
    };
    if base.is_zero() && amount.is_zero() {
        Vec::new()
    } else if base.is_negative() == amount.is_negative() || base.is_zero() || amount.is_zero() {
        vec![mk(base, amount)]
    } else {
        vec![mk(base, Amount::ZERO), mk(Amount::ZERO, amount)]
    }
}

/// The PDFO and military levy movements of a person in a document by income feature, from the parts
/// of [`crate::payroll::calc::taxes::tax_parts`]. The bases of the parts add up to `pdfo_base` and
/// `ml_base` of the document: the social benefit and the bases of the separate accrual documents of
/// the month are taken off the wages, or off the largest part.
pub fn part_movements(
    employee: Id,
    action: Period,
    parts: &crate::payroll::domain::rules::PdfoByFeature,
    pdfo_base: Amount,
    ml_base: Amount,
) -> Vec<RegMovement> {
    let target = parts
        .get(IncomeFeature::WAGES)
        .map(|_| IncomeFeature::WAGES)
        .or_else(|| {
            parts
                .iter()
                .max_by_key(|(f, p)| (p.pdfo_base.decimal().abs(), std::cmp::Reverse(*f)))
                .map(|(f, _)| f)
        });
    let pdfo_rest = pdfo_base - parts.iter().map(|(_, p)| p.pdfo_base).sum::<Amount>();
    let ml_rest = ml_base - parts.iter().map(|(_, p)| p.ml_base).sum::<Amount>();
    let mut out = Vec::new();
    for (f, p) in parts.iter() {
        let (pb, mb) = if Some(f) == target {
            (p.pdfo_base + pdfo_rest, p.ml_base + ml_rest)
        } else {
            (p.pdfo_base, p.ml_base)
        };
        out.extend(feature_tax_movements(
            employee,
            PayrollTax::Pdfo,
            action,
            Some(f),
            pb,
            p.pdfo,
        ));
        out.extend(feature_tax_movements(
            employee,
            PayrollTax::MilitaryLevy,
            action,
            Some(f),
            mb,
            p.military_levy,
        ));
    }
    out
}

/// The days of an accrual row: its own dates, else the month of action.
fn row_days(r: &AccrualRow) -> (chrono::NaiveDate, chrono::NaiveDate) {
    let from = r.from.or(r.to).unwrap_or_else(|| r.action.first_day());
    let to = r.to.or(r.from).unwrap_or_else(|| r.action.last_day());
    (from, to)
}

/// Where the accrual rows of one employee are charged: the expense account, the division and the
/// expense item of the employment terms on the days of the row ([`WagePlaces::on`]: a transfer sets
/// them from its date). These three are the same for the wages, their ESV and the vacation reserve,
/// and never come from the card.
///
/// П(С)БО 16 п. 7, 18, 19: an expense belongs to the period it is incurred in and to the division
/// that incurs it. The wages of the administration are administrative expenses, those of the staff
/// of a division that sells are selling expenses, and those of a workshop go to its production cost
/// (Інструкція № 291, рах. 23, 91–93). A row whose days are all in one place goes there whole; the
/// salary for the days before and after a transfer is already two rows. A row whose days lie on
/// both sides of the date of a transfer that changes the place (the indexation or a bonus of the
/// month, a retro recalculation) is split in proportion to the pay for time (the salary rows,
/// [`Method::Salary`]) of the same month in each place; without that pay (a vacation across the
/// date), by the calendar days of employment in each place. The norm does not fix the base of the
/// split: this is the accepted method, a provisional decision (Порядок № 1078 п. 4 абз. 6: the
/// indexation follows the time worked).
pub struct WageAccounts<'a> {
    places: &'a WagePlaces<'a>,
    /// The salary of a month of action by place.
    salary: HashMap<Period, Vec<(WageDims, Amount)>>,
}

impl<'a> WageAccounts<'a> {
    /// `rows`: the employee's rows the split may rely on (those of the document and of the separate
    /// accruals of the month).
    pub fn new<'r>(
        places: &'a WagePlaces<'a>,
        kinds: &Kinds,
        rows: impl IntoIterator<Item = &'r AccrualRow>,
    ) -> Result<Self> {
        let mut salary: HashMap<Period, Vec<(WageDims, Amount)>> = HashMap::new();
        for r in rows {
            if r.employee != places.employee().id
                || !kinds
                    .get(&r.kind)
                    .is_some_and(|k| k.method == Method::Salary)
            {
                continue;
            }
            let (from, to) = row_days(r);
            for (place, amount) in split_by_days(places.days(from, to), r.amount)? {
                let list = salary.entry(r.action).or_default();
                match list.iter_mut().find(|(a, _)| *a == place) {
                    Some((_, s)) => *s += amount,
                    None => list.push((place, amount)),
                }
            }
        }
        Ok(WageAccounts { places, salary })
    }

    /// The places of a row and the part of its amount in each; the parts add up to the amount. П1
    /// (`engine::gl::split_regulated_by`): first the regulated places ([`WageDims::regulated`]: the
    /// account, the division, the expense item) get their parts by the weights that the books
    /// without the R types have (the whole salary of the month in each place, or else the days of
    /// the row in each). Then the share of each is split between its places with the values of R by
    /// their own salary, or else by their days. So the accounts get exactly what they would get
    /// without the values of R, to the kopeck.
    pub fn of(&self, r: &AccrualRow) -> Result<Vec<(WageDims, Amount)>> {
        let (from, to) = row_days(r);
        // saturate: a month of action without salary splits by the days of the row
        // (`split_by_places` with no salary weights), as the doc above says
        let salary: &[(WageDims, Amount)] = self.salary.get(&r.action).map_or(&[], Vec::as_slice);
        split_by_places(r.amount, self.places.days(from, to), salary)
    }

    /// The place on a day (the ESV of a month without a row to lean on, a need of the reserve).
    pub fn on(&self, d: chrono::NaiveDate) -> WageDims {
        self.places.on(d)
    }

    /// The place on a day, with the account that a kind names for its debit (a forced absence, Дт
    /// 949): the division and the expense item come from the terms on that day.
    pub fn on_account(&self, d: chrono::NaiveDate, account: &str) -> WageDims {
        WageDims {
            expense_account: account.to_string(),
            ..self.on(d)
        }
    }
}

/// [`WageAccounts::of`] on its inputs: splits `amount` over the places of `days` (the calendar days
/// of the row in each); `salary` is the salary of the month of action by place.
fn split_by_places(
    amount: Amount,
    days: Vec<(WageDims, u32)>,
    salary: &[(WageDims, Amount)],
) -> Result<Vec<(WageDims, Amount)>> {
    let salary_of = |is: &dyn Fn(&WageDims) -> bool| -> Amount {
        salary
            .iter()
            .filter(|(s, _)| is(s))
            .map(|(_, a)| *a)
            .sum::<Amount>()
            // saturate: a key without amounts or balances is 0: the books have nothing for it
            .max_of(Amount::ZERO)
    };
    let mut groups: Vec<(WageDims, PlaceWeight)> = Vec::new();
    for (place, n) in &days {
        let key = place.regulated();
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, w)) => w.days += n,
            None => {
                let salary = salary_of(&|s| s.regulated() == key);
                groups.push((key, PlaceWeight { salary, days: *n }));
            }
        }
    }
    let rows: Vec<(WageDims, WageDims, PlaceWeight)> = days
        .into_iter()
        .map(|(place, n)| {
            let weight = PlaceWeight {
                salary: salary_of(&|s| *s == place),
                days: n,
            };
            let key = place.regulated();
            (place, key, weight)
        })
        .collect();
    engine::gl::split_regulated_by(amount, groups, rows, PlaceWeight::split, PlaceWeight::split)
}

/// The weight of a place in the split of a row ([`WageAccounts::of`]): its pay for time in the
/// month, or else the calendar days of the row in it.
#[derive(Debug, Clone, Copy)]
struct PlaceWeight {
    salary: Amount,
    days: u32,
}

impl PlaceWeight {
    /// One level of the split: by salary if some place has it, else by days; a single place takes
    /// all.
    fn split(amount: Amount, weights: &[PlaceWeight]) -> Result<Vec<Amount>> {
        let w: Vec<Amount> = if weights.iter().any(|w| w.salary.is_positive()) {
            weights.iter().map(|w| w.salary).collect()
        } else {
            weights
                .iter()
                .map(|w| Amount::from_int(i64::from(w.days)))
                .collect()
        };
        Ok(crate::payroll::domain::rules::split_by_weights(amount, &w))
    }
}

/// `amount` split by the days of each place ([`WagePlaces::days`]): the regulated places first,
/// then the share of each between its places with the values of R (П1,
/// `engine::gl::split_regulated`).
pub fn split_by_days(
    days: Vec<(WageDims, u32)>,
    amount: Amount,
) -> Result<Vec<(WageDims, Amount)>> {
    let rows: Vec<(WageDims, WageDims, Amount)> = days
        .into_iter()
        .map(|(place, n)| {
            let key = place.regulated();
            (place, key, Amount::from_int(i64::from(n)))
        })
        .collect();
    engine::gl::split_regulated(amount, rows, |a, w| {
        Ok(crate::payroll::domain::rules::split_by_weights(a, w))
    })
}

impl SubValues {
    /// The debit side of a wage entry charged to `place`: its division and its expense item, or
    /// else `item`, the seeded item of the entry («Заробітна плата», «ЄСВ»). This is the only
    /// builder of the analytics of a wage expense: the postings of the accruals, of their ESV and
    /// of the vacation reserve use it, and no field of the card
    /// (`payroll.wage_dimensions_follow_terms`).
    pub fn wage(place: &WageDims, item: Id) -> Self {
        SubValues {
            // saturate: a place without its own expense item takes the item of the accrual kind
            expense_item: Some(place.expense_item.unwrap_or(item)),
            division: place.division,
            dims: place.dims.clone(),
            ..Default::default()
        }
    }

    /// [`SubValues::wage`] for the ESV and the other charges on the wages: the division of the
    /// place, the item of the charge (the expense item of the terms is of the wages).
    pub fn charge(place: &WageDims, item: Id) -> Self {
        SubValues {
            expense_item: Some(item),
            division: place.division,
            dims: place.dims.clone(),
            ..Default::default()
        }
    }
}

/// Posts accrual rows: a `payroll.accruals` movement for each row and, for payable kinds, the entry
/// Dt expense account (or the kind's debit account, e.g. 378) Ct 661/663 with its
/// `payroll.settlements` movement. `cells`: the cell of each row's amount
/// ([`crate::payroll::calc::accrual_cells`], parallel to `rows`; if empty, the entries name no
/// cell). `vacation_kind`: the vacation kind if the rows are from a vacation document (it decides
/// which vacation pay the reserve covers,
/// [`crate::payroll::closing::payroll_vacation_reserve::charged_to_reserve`]). Returns the place
/// readers of the rows' employees, with their cards.
pub fn post_accrual_rows(
    ctx: &PostingCtx<'_>,
    chart: &Chart,
    kinds: &Kinds,
    rows: &[AccrualRow],
    cells: &[Option<String>],
    vacation_kind: Option<&str>,
    set: &mut MovementSet,
) -> Result<HashMap<Id, WagePlaces<'static>>> {
    let salary_item = seeded(ctx, engine::kinds::ExpenseItem::CODE, "salary")?;
    let pfu = ctx.catalog_by_code("counterparty", PFU_CODE)?.map(|c| c.id);
    // Vacation pay and compensation of unused vacation are charged to the vacation reserve while it
    // is in use: either the policy keeps one, or the balance of a reserve created earlier is used
    // until it is spent (НП(С)БО 11 п. 16; `reserve_in_use`). This is read at the first such row.
    let mut reserve = crate::payroll::closing::payroll_vacation_reserve::ReserveOfDocument::new(
        ctx,
        ctx.org(),
        ctx.date(),
        crate::model::policy::PayrollPolicy::from_policy(&ctx.policy()?)?.vacation_reserve,
    );
    let current_term = ctx.catalog_by_code("term", "current")?.map(|c| c.id);
    let mut employees: HashMap<Id, WagePlaces<'static>> = HashMap::new();
    for r in rows {
        if let std::collections::hash_map::Entry::Vacant(e) = employees.entry(r.employee) {
            e.insert(WagePlaces::load(ctx, &ctx.org(), Ref::new(r.employee))?);
        }
    }
    let accounts: HashMap<Id, WageAccounts<'_>> = employees
        .iter()
        .map(|(id, places)| Ok((*id, WageAccounts::new(places, kinds, rows)?)))
        .collect::<Result<_>>()?;
    for (i, r) in rows.iter().enumerate() {
        let emp = employees[&r.employee].employee();
        let k = kinds.require(&r.kind)?;
        let record = AccrualMove {
            employee: Ref::new(emp.id),
            kind: Ref::new(k.id),
            action_period: r.action,
            amount: r.amount.abs(),
            days: r.days.abs(),
            bonus_from: None,
            bonus_to: None,
            esv_period: r.esv_month,
        }
        .with_bonus(r.bonus_from, r.bonus_to);
        set.movement(record.signed(r.amount.is_negative()));
        if k.tax_only {
            // Already received by the employee (e.g. per diem above the norm): taxed only.
            continue;
        }
        let places = &accounts[&r.employee];
        // Where the kind names its own account (the reserve 471, 378, 949), the place of the row
        // takes the division and the item of the terms on the last day of the row.
        let at_end = || places.on(row_days(r).1);
        let to_reserve = crate::payroll::closing::payroll_vacation_reserve::charged_to_reserve(
            k.method,
            vacation_kind,
        ) && reserve.in_use()?;
        let debits: Vec<(String, WageDims, Amount)> = if to_reserve {
            vec![(RESERVE_ACCOUNT.to_string(), at_end(), r.amount)]
        } else if let Some(a) = &k.debit_account {
            vec![(a.clone(), at_end(), r.amount)]
        } else {
            places
                .of(r)?
                .into_iter()
                .map(|(place, amount)| (place.expense_account.clone(), place, amount))
                .collect()
        };
        if debits
            .iter()
            .any(|(d, _, _)| chart.is_under(d, engine::acc::STATE_FUNDS_RECEIVABLE.code()))
            && pfu.is_none()
        {
            return Err(Error::business(
                "Не знайдено контрагента «Пенсійний фонд України» (код pfu) для рахунку 378",
            ));
        }
        let cr = SubValues {
            employee: Some(emp.id),
            ..Default::default()
        };
        // Кт 661 / 663 also raises the debt to the employee in `payroll.settlements`. The entry
        // takes the amount of the row (`accruals/<i>/amount`), and the entries of a row split
        // between places add up to it.
        for (debit, place, amount) in debits {
            if amount.is_zero() && !r.amount.is_zero() {
                continue;
            }
            let mut dr = SubValues {
                counterparty: pfu,
                employee: Some(emp.id),
                term: current_term,
                ..SubValues::wage(&place, salary_item)
            };
            if debit == RESERVE_ACCOUNT {
                // Using the provision takes its pay part: the item on 471 is «Заробітна плата», not
                // the item of the terms.
                dr.expense_item = Some(salary_item);
            }
            push(
                set,
                chart,
                explained(
                    entry(
                        chart,
                        &debit,
                        &dr,
                        &k.credit_account,
                        &cr,
                        amount,
                        format!("{}: {} за {}", k.name, emp.name, r.action.label_ua()),
                    )?
                    // The sub-account of 81 by the nature of the kind (Інструкція № 291, рахунок
                    // 81), past the credit 661 / 663 and the item of the wages.
                    .element(k.class8_account.element()),
                    cells.get(i).and_then(Option::as_ref),
                ),
            );
        }
    }
    drop(accounts);
    Ok(employees)
}

/// Withholding entries of an employee by settlement account (`(account, gross, pdfo, ml)` from
/// [`crate::payroll::calc::taxes::settlement_split`]): PDFO Dt 661/663 Ct 641, military levy Dt
/// 661/663 Ct 642, each lowering the debt in `payroll.settlements`. `cells`: the cells of the
/// employee's PDFO and military levy (`taxes/<k>/pdfo`, `taxes/<k>/militaryLevy`). The entries of
/// the split accounts add up to them, so each entry names its cell. `employee`, `name`: the
/// employee of the entries and the name used in their text.
#[expect(
    clippy::too_many_arguments,
    reason = "the employee, his split, the period and the cells of one set of entries"
)]
pub fn post_withholdings(
    ctx: &dyn PostingReads,
    chart: &Chart,
    employee: Id,
    name: &str,
    split: &[(String, Amount, Amount, Amount)],
    p: Period,
    cells: [Option<String>; 2],
    set: &mut MovementSet,
) -> Result<()> {
    let [pdfo_cell, ml_cell] = cells;
    // The taxes and the accounts of their settlements from their cards.
    let pdfo_tax = engine::core_catalogs::require_tax_settlement(ctx, PDFO_ITEM)?;
    let ml_tax = engine::core_catalogs::require_tax_settlement(ctx, MILITARY_LEVY_ITEM)?;
    let (tax_pdfo, tax_ml) = (pdfo_tax.id(), ml_tax.id());
    let dr = SubValues {
        employee: Some(employee),
        ..Default::default()
    };
    for (account, _gross, pdfo, ml) in split {
        if !pdfo.is_zero() {
            push(
                set,
                chart,
                explained(
                    entry(
                        chart,
                        account,
                        &dr,
                        pdfo_tax.account(),
                        &SubValues {
                            tax: Some(tax_pdfo),
                            ..Default::default()
                        },
                        *pdfo,
                        format!("ПДФО за {}: {name}", p.label_ua()),
                    )?,
                    pdfo_cell.as_ref(),
                ),
            );
        }
        if ml.is_zero() {
            continue;
        }
        push(
            set,
            chart,
            explained(
                entry(
                    chart,
                    account,
                    &dr,
                    ml_tax.account(),
                    &SubValues {
                        tax: Some(tax_ml),
                        ..Default::default()
                    },
                    *ml,
                    format!("Військовий збір за {}: {name}", p.label_ua()),
                )?,
                ml_cell.as_ref(),
            ),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    /// A wage place on `account` with project `set` (0 means none).
    fn place(account: &str, set: u8) -> WageDims {
        let mut dims = Analytics::new();
        if set > 0 {
            let code = engine::analytics::AnalyticTypeCode::parse("user.t1").unwrap();
            dims.set(code, Id::from_u128(u128::from(set)));
        }
        WageDims {
            expense_account: account.to_string(),
            division: None,
            expense_item: None,
            dims,
        }
    }

    /// The sums of `parts` by the regulated place.
    fn by_regulated(parts: &[(WageDims, Amount)]) -> Vec<(WageDims, Amount)> {
        let mut out: Vec<(WageDims, Amount)> = Vec::new();
        for (p, x) in parts {
            let key = p.regulated();
            match out.iter_mut().find(|(k, _)| *k == key) {
                Some((_, s)) => *s += *x,
                None => out.push((key, *x)),
            }
        }
        out
    }

    /// Scenario `analytics/wage-transfer-project-kopeck-by-regulated-account`: the bonus 1 000,22
    /// is split over the salary of the month (92 «Кишеня» 5 714,29, 92 «Ліхтар» 4 761,90, 93
    /// 9 523,81). By the regulated places this gives 523,92 / 476,30, as without the projects;
    /// splitting over the three places at once would give 523,93 to account 92.
    #[test]
    fn the_projects_do_not_move_a_kopeck_between_the_accounts() {
        let (pocket, lantern, sales) = (place("92", 1), place("92", 2), place("93", 0));
        let days = vec![
            (pocket.clone(), 8),
            (lantern.clone(), 7),
            (sales.clone(), 14),
        ];
        let salary = vec![
            (pocket.clone(), a("5714.29")),
            (lantern.clone(), a("4761.90")),
            (sales.clone(), a("9523.81")),
        ];
        let parts = split_by_places(a("1000.22"), days, &salary).unwrap();
        assert_eq!(
            parts,
            vec![
                (pocket, a("285.77")),
                (lantern, a("238.15")),
                (sales, a("476.30"))
            ]
        );
    }

    proptest::proptest! {
        /// П1: whatever the projects of the places, the accounts get what they would get without
        /// them, both in the split of a row by the salary of the month or by the days
        /// ([`split_by_places`]) and in the split of the salary by the days ([`split_by_days`]).
        #[test]
        fn the_regulated_places_get_what_they_get_without_projects(
            places in proptest::collection::vec((0usize..3, 0u8..3, 1u32..31, 0i64..3_000_000), 1..7),
            amount in -1_000_000i64..10_000_000,
        ) {
            let accounts = ["23", "92", "93"];
            let mut days: Vec<(WageDims, u32)> = Vec::new();
            let mut salary: Vec<(WageDims, Amount)> = Vec::new();
            for (acc, set, n, s) in &places {
                let p = place(accounts[*acc], *set);
                if days.iter().any(|(d, _)| *d == p) {
                    continue;
                }
                days.push((p.clone(), *n));
                salary.push((p, Amount::from_scaled(*s)));
            }
            let mut plain_days: Vec<(WageDims, u32)> = Vec::new();
            for (p, n) in &days {
                match plain_days.iter_mut().find(|(k, _)| *k == p.regulated()) {
                    Some((_, t)) => *t += n,
                    None => plain_days.push((p.regulated(), *n)),
                }
            }
            let plain_salary = by_regulated(&salary);
            let amount = Amount::from_scaled(amount);
            let with = split_by_places(amount, days.clone(), &salary).unwrap();
            let without = split_by_places(amount, plain_days.clone(), &plain_salary).unwrap();
            proptest::prop_assert_eq!(by_regulated(&with), without);
            proptest::prop_assert_eq!(with.iter().map(|(_, x)| *x).sum::<Amount>(), amount);
            let with = split_by_days(days, amount).unwrap();
            let without = split_by_days(plain_days, amount).unwrap();
            proptest::prop_assert_eq!(by_regulated(&with), without);
        }
    }

    #[test]
    fn tax_movements_follow_signs() {
        let e = Id::from_u128(7);
        let p: Period = "2026-02".parse().unwrap();
        let esv = PayrollTax::Esv;
        assert!(tax_movements(e, esv, p, Amount::ZERO, Amount::ZERO).is_empty());
        let m = tax_movements(e, esv, p, a("5000"), a("1100"));
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].sign, 1);
        // decrease: both negative → one expense with positive resources
        let m = tax_movements(e, esv, p, a("-2000"), a("-440"));
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].sign, -1);
        assert_eq!(
            m[0].values,
            vec![
                ("base".to_string(), engine::ResValue::Amount(a("2000"))),
                ("amount".to_string(), engine::ResValue::Amount(a("440")))
            ]
        );
        // Only the amount changes (the base is already at the maximum), so there is one movement.
        let m = tax_movements(e, esv, p, Amount::ZERO, a("-0.01"));
        assert_eq!((m.len(), m[0].sign), (1, -1));
        // Opposite signs → two movements.
        let m = tax_movements(e, esv, p, a("10"), a("-1"));
        assert_eq!(m.len(), 2);
        assert_eq!((m[0].sign, m[1].sign), (1, -1));
    }
}
