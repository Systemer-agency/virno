//! `payroll.df4_persons_match_ledger` (hand-written): 4ДФ agrees with the books **by person**. For
//! every quarter and every natural person (identified by the РНОКПП of графа 2; a record without
//! one stands for itself):
//!
//! * **ПДФО** withheld in the books equals the ПДФО that, by the data of 4ДФ, was withheld from the
//!   person ([`crate::payroll::regforms::persons::df4_by_person`]: the tax rows of the accrual
//!   documents (acts included) and the taxes withheld by the payment of a fee advance, by the
//!   person paid). In the books it is Кт − Дт 641 (subconto «Податок» = ПДФО) against Дт 661 / 663
//!   with the person in the subconto «Працівник» (any document except the opening balances,
//!   including a manual operation) and against Дт 685 with the person as the counterparty of an act
//!   or a «Виплата зарплати» (a civil-law fee under the policy);
//! * **військовий збір**: the same with 642;
//! * **paid**: Дт 661 / 663 (and 685 of «Виплата зарплати») Кт money (30, 31, 33) by person (a
//!   returned overpayment, Дт money Кт 66x, is not counted) equals what the spread of the payments
//!   in 4ДФ gave that person (графа 3 and the payments 4ДФ warns about).
//!
//! `payroll.reports_match_ledger` ([`super::reports`]) checks the month's total; this rule checks
//! it by person. Tax withheld from one person and shown in 4ДФ under another (say, a payment of an
//! act of Олійник made out to Кравець: Кт 641 from Дт 663 Кравець, while 4ДФ shows the act's tax
//! under Олійник and nothing under Кравець) keeps the totals equal but breaks this rule. The norm:
//! the calculation shows the income and the withheld tax **for every person** (ПКУ п. 176.2 «б»;
//! Порядок № 4, 4ДФ графи 2–5), reporting is based on the data of the books (Закон № 996-XIV ст. 11
//! ч. 1; ПКУ п. 44.1), and the analytics of 66 are kept for each employee (Інструкція № 291,
//! рах. 66; Закон № 996-XIV ст. 9 ч. 3).
//!
//! The period is a quarter, not a month. A monthly payroll and the withholding of its taxes are one
//! document, and so are an act and the withholding on its fee (on the date of the act, ПКУ
//! пп. 168.1.1, 168.1.5); a fee advance paid before the act is withheld by its payment. Both sides
//! take the date of the document, so a quarter hides no difference, and it also makes the period of
//! the finding that of the quarterly ФОП form. The Дія Сіті surcharge (Дт 949 Кт 641) is the
//! employer's tax, not withheld from the person, and is on neither side. The income of a ФОП
//! (ознака 157) and dividends (ознака 109) are other sources with their own rules
//! (`payroll.reports_match_ledger` lines, `finance.*`).
//!
//! A new rule: `In·Warn` until its findings on the cases and the demo databases are triaged.

use std::collections::BTreeMap;

use chrono::NaiveDate;

use engine::acc::{self, AnyAccount};
use engine::core_catalogs::CounterpartyData;
use engine::prelude::*;
use engine::report::std_params;
use engine::typed::TypedRow;
use engine::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};
use serde_json::json;

use crate::domain::text::fmt_amount;
use crate::hr::Employee;
use crate::payroll::documents::gph_act::GPH_ACT;
use crate::payroll::documents::salary_payment::PAYMENT_DOC;
use crate::payroll::regforms::persons::df4_by_person;
use crate::payroll::registers::payroll_taxes::{TAXES, tax};
use crate::payroll::rules::in_area;

/// Code of the rule.
pub const DF4_PERSONS_MATCH_LEDGER: &str = "payroll.df4_persons_match_ledger";

/// Settlements with individuals that are analyzed by employee (Інструкція № 291, рах. 66).
const BY_EMPLOYEE: &[AnyAccount] = &[acc::WAGES.any(), acc::OTHER_EMPLOYEE_PAYMENTS.any()];

/// A civil-law fee under the policy (`gphSettlementAccount`): analyzed by counterparty and counted
/// only for the act and «Виплата зарплати» (685 is also the account of every other creditor).
const GPH_OTHER: AnyAccount = acc::OTHER_CREDITORS.any();

/// The three sums compared.
#[derive(Debug, Default, Clone, Copy)]
struct Sums {
    pdfo: Decimal,
    ml: Decimal,
    net: Decimal,
}

/// A person: the key and the displayed name.
#[derive(Debug, Clone)]
struct Person {
    key: String,
    name: String,
}

/// A cache of the persons behind employee records and counterparties.
#[derive(Default)]
struct Persons {
    employees: BTreeMap<Id, Person>,
    counterparties: BTreeMap<Id, Person>,
}

impl Persons {
    fn employee(&mut self, ctx: &ReadCtx<'_>, id: &Id) -> Result<Person> {
        if let Some(p) = self.employees.get(id) {
            return Ok(p.clone());
        }
        let e = Employee::load(ctx, id)?;
        let p = Person {
            key: person_key(&e.rnokpp, id),
            name: e.name,
        };
        self.employees.insert(*id, p.clone());
        Ok(p)
    }

    fn counterparty(&mut self, ctx: &ReadCtx<'_>, id: &Id) -> Result<Person> {
        if let Some(p) = self.counterparties.get(id) {
            return Ok(p.clone());
        }
        let p = match ctx.catalog_item_opt(id)? {
            Some(c) => {
                let code = c.data.text_at(CounterpartyData::F.edrpou)?;
                let rnokpp = if kernel::requisites::check_rnokpp(&code).is_ok() {
                    code
                } else {
                    String::new()
                };
                Person {
                    key: person_key(&rnokpp, id),
                    name: c.name,
                }
            }
            None => Person {
                key: person_key("", id),
                name: id.to_string(),
            },
        };
        self.counterparties.insert(*id, p.clone());
        Ok(p)
    }
}

/// The key of a natural person in 4ДФ: the РНОКПП (графа 2), otherwise the record itself.
fn person_key(rnokpp: &str, id: &Id) -> String {
    if rnokpp.is_empty() {
        format!("id:{id}")
    } else {
        format!("r:{rnokpp}")
    }
}

/// The ledger side by (person key, month), with the persons' names.
struct Ledger {
    sums: BTreeMap<(String, Period), Sums>,
    first: Option<Period>,
    last: Option<Period>,
}

/// Which of the three sums an entry adds to.
#[derive(Clone, Copy)]
enum Measure {
    Pdfo,
    Ml,
    Net,
}

fn add(s: &mut Sums, m: Measure, v: Decimal) {
    match m {
        Measure::Pdfo => s.pdfo += v,
        Measure::Ml => s.ml += v,
        Measure::Net => s.net += v,
    }
}

/// Кт − Дт 641 / 642 (ПДФО, військовий збір) and Дт − Кт 66x against money, up to `to`, by the
/// person on the settlement side.
fn ledger(
    ctx: &ReadCtx<'_>,
    org: &Id,
    to: Option<NaiveDate>,
    persons: &mut Persons,
) -> Result<Ledger> {
    let chart = ctx.chart()?;
    // Takes the taxes and their settlement accounts from their cards; a database without the item
    // has no entries for the tax.
    let tax_query =
        |code: &str, measure: Measure| -> Result<Option<(String, Measure, Option<String>)>> {
            Ok(engine::core_catalogs::tax_settlement(ctx, code)?
                .map(|s| (s.account().to_string(), measure, Some(s.id().to_string()))))
        };
    let taxes = [
        tax_query(tax::PDFO_ITEM, Measure::Pdfo)?,
        tax_query(tax::MILITARY_LEVY_ITEM, Measure::Ml)?,
    ];
    let mut types: BTreeMap<Id, String> = BTreeMap::new();
    let mut out = Ledger {
        sums: BTreeMap::new(),
        first: None,
        last: None,
    };
    let under = |acc: &str, list: &[AnyAccount]| list.iter().any(|a| chart.is_under(acc, a.code()));
    let queries: Vec<(String, Measure, Option<String>)> = taxes
        .into_iter()
        .flatten()
        .chain(
            BY_EMPLOYEE
                .iter()
                .chain([&GPH_OTHER])
                .map(|a| (a.code().to_string(), Measure::Net, None)),
        )
        .collect();
    for (account, measure, item) in queries {
        let account = account.as_str();
        for e in ctx.gl_entries(&EntryQuery {
            org: Some(*org),
            to,
            account: Some(account.into()),
            ..Default::default()
        })? {
            let t = match types.get(&e.recorder_id) {
                Some(t) => t.clone(),
                None => {
                    let t = ctx
                        .document_opt(&e.recorder_id)?
                        .map(|d| d.doc_type)
                        // saturate: an entry whose document is gone (deleted from the books) has no document type
                        .unwrap_or_default();
                    types.insert(e.recorder_id, t.clone());
                    t
                }
            };
            // The opening balances: the settlements of the previous program.
            if t.starts_with("opening") {
                continue;
            }
            let g = &e.entry;
            // (the account of the entry, its subcontos, the other side, its subcontos, sign)
            let sides = [
                (&g.cr, &g.cr_sub, &g.dr, &g.dr_sub, Decimal::ONE),
                (&g.dr, &g.dr_sub, &g.cr, &g.cr_sub, -Decimal::ONE),
            ];
            for (acc, subs, other, other_subs, sign) in sides {
                if !chart.is_under(acc, account) {
                    continue;
                }
                let (settlement, settlement_subs, sign) = match measure {
                    Measure::Pdfo | Measure::Ml => {
                        let of = chart
                            .get(acc)
                            .and_then(|a| a.subconto_index("tax"))
                            .and_then(|i| subs[i].clone());
                        if of != item {
                            continue;
                        }
                        (other, other_subs, sign)
                    }
                    // Дт 66x Кт money is a payment (the debit side of 66x, where `sign` is −1). A
                    // returned overpayment (Дт money Кт 66x) is not a payment of income: 4ДФ does
                    // not subtract it from графа 3, which does not include what was paid beyond the
                    // accruals.
                    Measure::Net => {
                        if !under(other, acc::MONEY.members()) || sign == Decimal::ONE {
                            continue;
                        }
                        (acc, subs, Decimal::ONE)
                    }
                };
                let person = if under(settlement, BY_EMPLOYEE) {
                    chart
                        .get(settlement)
                        .and_then(|a| a.subconto_index("employee"))
                        .and_then(|i| settlement_subs[i].clone())
                        // A subconto that is not an id means a damaged database, and the error
                        // names the analytics; a person is never left undetermined.
                        .map(|s| {
                            engine::stored_subconto(
                                ctx.app(),
                                "employee",
                                Some(settlement),
                                Some(&s),
                            )
                        })
                        .transpose()?
                        .flatten()
                        .map(|id| persons.employee(ctx, &id))
                        .transpose()?
                } else if chart.is_under(settlement, GPH_OTHER.code())
                    && (t == PAYMENT_DOC || t == GPH_ACT)
                {
                    chart
                        .get(settlement)
                        .and_then(|a| a.subconto_index("counterparty"))
                        .and_then(|i| settlement_subs[i].clone())
                        // A subconto that is not an id means a damaged database, and the error
                        // names the analytics; a person is never left undetermined.
                        .map(|s| {
                            engine::stored_subconto(
                                ctx.app(),
                                "counterparty",
                                Some(settlement),
                                Some(&s),
                            )
                        })
                        .transpose()?
                        .flatten()
                        .map(|id| persons.counterparty(ctx, &id))
                        .transpose()?
                } else {
                    None
                };
                let Some(person) = person else {
                    continue;
                };
                let month = Period::of(e.moment.date);
                // saturate: the first month of the fold: if there is none yet, the month of this
                // entry
                out.first = Some(out.first.map_or(month, |f| f.min(month)));
                // saturate: the last month of the fold: if there is none yet, the month of this
                // entry
                out.last = Some(out.last.map_or(month, |l| l.max(month)));
                add(
                    out.sums.entry((person.key, month)).or_default(),
                    measure,
                    g.amount.decimal() * sign,
                );
            }
        }
    }
    Ok(out)
}

/// «I квартал 2026» ([`kernel::TaxPeriod::label_ua`]).
fn quarter_label(q: Period) -> Result<String> {
    let year = kernel::Year::new(q.year()).map_err(|e| Error::internal(e.to_string()))?;
    let quarter = kernel::TaxPeriod::quarter(year, q.quarter())
        .map_err(|e| Error::internal(e.to_string()))?;
    Ok(quarter.label_ua())
}

/// `payroll.df4_persons_match_ledger`.
pub struct Df4PersonsMatchLedger;

impl Invariant for Df4PersonsMatchLedger {
    fn code(&self) -> &str {
        DF4_PERSONS_MATCH_LEDGER
    }

    fn label(&self) -> &str {
        "4ДФ за кожною особою відповідає Головній книзі: утримані ПДФО і військовий збір, виплачені суми"
    }

    fn norm(&self) -> &str {
        "ПКУ п. 176.2 «б» (податковий розрахунок — дохід і утриманий податок за кожною особою), пп. 168.1.1, 168.1.2 (податок утримується з доходу платника під час нарахування чи виплати); Закон № 996-XIV ст. 11 ч. 1 (звітність — на підставі даних обліку), ст. 9 ч. 3 абз. 2 (аналітичні дані тотожні синтетичним); Інструкція № 291, рах. 66 (аналітичний облік — за кожним працівником); Порядок заповнення податкового розрахунку (наказ Мінфіну № 4 у ред. № 243), 4ДФ графи 2–5 (норму ще звіряємо)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("ПКУ", "п. 176.2 «б»", 2026, 11, 1))
            .also(Basis::verified("Закон № 996-XIV", "ст. 11 ч. 1", 2026, 4, 1))
            .also(Basis::new(
                "Порядок заповнення та подання податкового розрахунку (наказ Мінфіну від 13.01.2015 № 4)",
                "у ред. наказу № 243, 4ДФ графи 2–5 (норму ще звіряємо)",
            ))
            .area("payroll")
            .level(Level::L3)
            // A new rule: a warning until the triage.
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since("0.13.1")
            .cost(Cost::PerOrgPeriod)
            .registers(&[TAXES])
            .accounts(&engine::core_catalogs::tax_account_scope(&[
                acc::WAGES.code(),
                acc::OTHER_EMPLOYEE_PAYMENTS.code(),
                acc::OTHER_CREDITORS.code(),
            ]))
            .legal_paths(&[PAYMENT_DOC])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let read = &ctx.read;
        let mut persons = Persons::default();
        // Whole quarters: the area widened to the quarter of its end.
        let to = area.to.map(|t| {
            let q = Period::of(t).quarter_start();
            q.quarter_end().last_day()
        });
        let books = ledger(read, org, to, &mut persons)?;
        let (Some(first), Some(last)) = (books.first, books.last) else {
            return Ok(());
        };
        let last = match to {
            Some(t) => Period::of(t).max(last),
            None => last,
        };
        // The 4ДФ side, by person.
        let mut df: BTreeMap<(String, Period), Sums> = BTreeMap::new();
        for ((emp, m), s) in df4_by_person(read, org, first, last)? {
            let p = persons.employee(read, &emp)?;
            let e = df.entry((p.key, m)).or_default();
            e.pdfo += s.pdfo.decimal();
            e.ml += s.ml.decimal();
            e.net += s.net.decimal();
        }
        let names: BTreeMap<String, String> = persons
            .employees
            .values()
            .chain(persons.counterparties.values())
            .map(|p| (p.key.clone(), p.name.clone()))
            .collect();
        // Keyed by (quarter, person).
        let mut quarters: BTreeMap<(Period, String), (Sums, Sums)> = BTreeMap::new();
        for ((key, m), s) in &books.sums {
            let e = &mut quarters
                .entry((m.quarter_start(), key.clone()))
                .or_default()
                .0;
            e.pdfo += s.pdfo;
            e.ml += s.ml;
            e.net += s.net;
        }
        for ((key, m), s) in &df {
            let e = &mut quarters
                .entry((m.quarter_start(), key.clone()))
                .or_default()
                .1;
            e.pdfo += s.pdfo;
            e.ml += s.ml;
            e.net += s.net;
        }
        for ((q, key), (l, f)) in quarters {
            let end = q.quarter_end().last_day();
            if !q.through(q.quarter_end()).any(|m| in_area(area, m)) {
                continue;
            }
            let name = names.get(&key).cloned().unwrap_or_else(|| key.clone());
            let quarter = quarter_label(q)?;
            for (what, column, ledger, report) in [
                ("ПДФО", "Кт 641 «ПДФО»", l.pdfo, f.pdfo),
                ("військовий збір", "Кт 642 «Військовий збір»", l.ml, f.ml),
                (
                    "виплачено",
                    "Дт 661, 663, 685 з рахунків грошей",
                    l.net,
                    f.net,
                ),
            ] {
                let (ledger, report) = (Amount::new(ledger), Amount::new(report));
                let diff = ledger - report;
                // not-a-norm: algorithm: the unit of rounding: 1 kopiyka of the tolerance between the register and the report
                if diff.abs() <= Amount::new(Decimal::new(1, 2)) {
                    continue;
                }
                let tax = what != "виплачено";
                let message = if tax {
                    format!(
                        "{name}: {} — {what}, утриманий за обліком ({column} з розрахунків з цією особою), {} грн, а в даних 4ДФ цієї особи — {} грн (різниця {})",
                        quarter,
                        fmt_amount(ledger),
                        fmt_amount(report),
                        fmt_amount(diff)
                    )
                } else {
                    format!(
                        "{name}: {} — виплачено за обліком ({column}) {} грн, а в даних 4ДФ цієї особи — {} грн (різниця {})",
                        quarter,
                        fmt_amount(ledger),
                        fmt_amount(report),
                        fmt_amount(diff)
                    )
                };
                out.push(
                    Finding::new(message)
                        .key(json!({"quarter": q, "person": key, "part": what}))
                        .at(end)
                        .magnitude(diff.abs().decimal())
                        .cause(if tax {
                            "Податок утримано з однієї особи (проводка за її аналітикою), а 4ДФ показує його за іншою особою або не показує зовсім: виплата за актом іншого виконавця, ручна проводка утримання, утримання без документа нарахування"
                        } else {
                            "Виплату за обліком проведено цій особі, а 4ДФ відносить її іншій особі або не бачить: виплата за актом іншого виконавця, виплата за 663 чи 685 банківським або касовим документом без «Виплати зарплати», ручна проводка"
                        })
                        .fix("Звірте картку рахунку 641 / 642 і 661 / 663 / 685 за особою з відомістю 4ДФ за квартал; помилкову виплату скасуйте (Скасувати проведення) і введіть виплату тій особі, якій нараховано, ручну проводку замініть документом нарахування чи виплати")
                        .link(Link::Report {
                            code: "payroll.tax_report".into(),
                            params: std_params(org, q.first_day(), end, json!({})),
                        })
                        .details(json!({
                            "quarter": q,
                            "person": key,
                            "part": what,
                            "ledger": ledger,
                            "report": report,
                            "difference": diff,
                        })),
                );
            }
        }
        Ok(())
    }
}
