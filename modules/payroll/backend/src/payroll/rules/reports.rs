//! `payroll.reports_match_ledger` (template Т9 `FormLine` with the filing gate): the tax
//! calculation of a month (J0500111: annex 4ДФ with the accrued PDFO and military levy, annex Д1
//! with the ESV) agrees with the books:
//!
//! * 4ДФ графа 4а (accrued PDFO) = Кт − Дт 641 (subconto «Податок» = ПДФО) of the month's payroll
//!   documents. The PDFO on a civil-law or gig fee is accrued and withheld by the act on its date
//!   (Дт 663 / 685 Кт 641, ПКУ пп. 168.1.1, 168.1.5), so the act is compared like any accrual
//!   document, by its own entries. The entries of the calculator `payroll.gph_advance` (the tax an
//!   advance before the act withheld, booked back on behalf of the act) are not the accrual of the
//!   month (the act's tax is in the 4ДФ of the month of the act);
//! * 4ДФ графа 5а (accrued military levy) = Кт − Дт 642 (військовий збір), the same way; both also
//!   against 63x (the taxes withheld from a ФОП, ознака 157) and 671 (from an individual's
//!   dividends, ознака 109, withheld at accrual, пп. 170.5.4 ПКУ);
//! * 4ДФ ознака 109 графа 3а (dividends accrued to individuals) = Кт 671 from Дт 44 with a `PERSON`
//!   / `FOP` participant in the subconto: a manual accrual that 4ДФ does not show is a finding;
//! * Д1 графа 20 (ESV) = Кт − Дт 651 (ЄСВ) of the month's payroll documents.
//!
//! Reporting is based on the data of the books (Закон № 996-XIV ст. 11 ч. 1); Порядок заповнення
//! податкового розрахунку (наказ Мінфіну № 4 у ред. № 243), the redaction **(unverified)**. Gate
//! `APPROVE`, outcome `BUSINESS`: filling J0500111 / J0500110 refuses the export on a finding
//! (`FormLine::filing`), and `integrity.start` reports it for every month with payroll documents.
//! The surcharges for a month in which a Дія Сіті resident does not comply (Дт 949 Кт 641, Дт 9x Кт
//! 651 of the closing document) are in the calculation of that month; the surcharge of the end of
//! the transition period is not.

use std::collections::BTreeMap;

use engine::acc::{self, AnyAccount};
use engine::core_catalogs::CounterpartyKind;
use engine::invariants::{FormLine, FormSource, LineBreach, LineCheck, Span, Term};
use engine::prelude::*;
use engine::report::std_params;
use engine::{Area, Basis, CheckCtx, Cost, Finding, Gate, Level, Outcome, RuleMeta};
use serde_json::json;

use crate::domain::text::fmt_amount;
use crate::payroll::calculators::gph_advance::CODE as ADVANCE_CALC;
use crate::payroll::documents::salary_payment::PAYMENT_DOC;
use crate::payroll::regforms::tax_calc::tax_calc;
use crate::payroll::registers::ledger_rules::ACCRUING;
use crate::payroll::registers::payroll_taxes::{TAXES, tax};
use crate::payroll::rules::{SINCE, in_area};

/// Code of the rule.
pub const REPORTS_MATCH_LEDGER_CODE: &str = "payroll.reports_match_ledger";

/// The totals of the annexes of the month's tax calculation.
fn report_lines(ctx: &ReadCtx<'_>, org: &Id, span: &Span) -> Result<BTreeMap<String, Amount>> {
    let calc = tax_calc(ctx, org, Period::of(span.to))?;
    let pdfo: Amount = calc.df.iter().map(|r| r.pdfo_accrued).sum();
    let ml: Amount = calc.df.iter().map(|r| r.ml_accrued).sum();
    // Rows with КТН 3 reduce the ESV of an earlier month: they are positive in Д1 and negative
    // here.
    let esv: Amount = calc.d1.iter().map(|r| r.signed_esv()).sum();
    let dividends: Amount = calc
        .df
        .iter()
        .filter(|r| r.income_code == DIVIDENDS_CODE)
        .map(|r| r.accrued)
        .sum();
    Ok(BTreeMap::from([
        ("pdfo".to_string(), pdfo),
        ("military_levy".to_string(), ml),
        ("esv".to_string(), esv),
        ("dividends".to_string(), dividends),
    ]))
}

/// Ознака доходу 109 — dividends (дод. 2 Порядку № 4).
const DIVIDENDS_CODE: &str = "109";

/// The account of the dividends accrued (Інструкція № 291 субрах. 671).
const DIVIDENDS_ACCOUNT: &str = engine::acc::DIVIDENDS_PAYABLE.code();

/// Whether the counterparty `cp` (an id in a subconto) is an individual (`PERSON`, `FOP`), cached.
fn is_individual(ctx: &ReadCtx<'_>, cp: &str, kinds: &mut BTreeMap<String, bool>) -> Result<bool> {
    if let Some(v) = kinds.get(cp) {
        return Ok(*v);
    }
    let v = match Id::parse(cp) {
        // The kind of a counterparty card, strictly: another card (an employee) is no participant
        // of these, an unknown stored kind is an error naming the card.
        Ok(id) => match ctx.catalog_item_opt(&id)? {
            Some(c) => CounterpartyKind::of(&c)?.is_some_and(CounterpartyKind::is_natural_person),
            None => false,
        },
        // saturate: a subconto value that is not an id is not a counterparty card
        Err(_) => false,
    };
    kinds.insert(cp.to_string(), v);
    Ok(v)
}

/// The month's Кт 671 from Дт 44 for participants who are individuals (`PERSON`, `FOP`): the
/// dividends 4ДФ shows under ознака 109, from accrual documents and manual operations alike. An
/// entry without the participant in the subconto does not count as an individual's.
fn dividends_of_individuals(ctx: &ReadCtx<'_>, org: &Id, span: &Span) -> Result<Amount> {
    let mut sum = Amount::ZERO;
    let mut kinds: BTreeMap<String, bool> = BTreeMap::new();
    for e in ctx.gl_entries(&EntryQuery {
        org: Some(*org),
        from: Some(span.from),
        to: Some(span.to),
        cr: Some(DIVIDENDS_ACCOUNT.into()),
        ..Default::default()
    })? {
        let g = &e.entry;
        if !g.dr.starts_with(engine::acc::RETAINED_EARNINGS.code()) {
            continue;
        }
        let Some(cp) = g.cr_sub[0].clone().filter(|s| !s.is_empty()) else {
            continue;
        };
        let individual = is_individual(ctx, &cp, &mut kinds)?;
        if individual {
            sum += g.amount;
        }
    }
    Ok(sum)
}

/// The codes of the «Податки» items for the compared taxes (also the keys of the form lines); their
/// accounts come from their cards (`engine::core_catalogs::tax_settlement`).
const TAX_CODES: &[&str] = &[tax::PDFO_ITEM, tax::MILITARY_LEVY_ITEM, tax::ESV_ITEM];

/// The settlement accounts of the taxes in `codes` that the database has, with their codes.
fn tax_accounts(
    ctx: &ReadCtx<'_>,
    codes: &[&'static str],
) -> Result<Vec<(engine::core_catalogs::TaxSettlement, &'static str)>> {
    let mut out = Vec::new();
    for &code in codes {
        if let Some(s) = engine::core_catalogs::tax_settlement(ctx, code)? {
            out.push((s, code));
        }
    }
    Ok(out)
}

/// The accounts that correspond with the PDFO and military levy of 4ДФ: settlements with employees
/// and civil-law contractors (Дт 661 / 663 / 685 Кт 641 / 642), with ФОП suppliers (Дт 631 / 632:
/// ознака 157, withheld when the registration is not confirmed, п. 177.8 ПКУ) and with participants
/// (Дт 671: dividends, ознака 109, withheld at accrual, пп. 170.5.4 ПКУ).
const WITHHELD_FROM: &[AnyAccount] = &[
    acc::EMPLOYEE_PAYMENTS.any(),
    acc::OTHER_CREDITORS.any(),
    acc::SUPPLIERS_GROUP.any(),
    acc::DIVIDENDS_PAYABLE.any(),
];

/// Whether an entry of the closing document is the surcharge for a month in which a Дія Сіті
/// resident does not comply (the step `payroll.diia_city_check`, «Донарахування … за <місяць>»):
/// the calculation of that month reports it (PDFO at 18 %, ESV at 22 %). The surcharge for the last
/// three months at the end of the transition period is not in the calculation.
fn month_surcharge(source: &str, content: &str, span: &Span) -> bool {
    source == DIIA_STEP
        && content.contains(&format!("за {}:", span.label))
        && !content.contains("перехідний період закінчився")
}

/// The closing step of a Дія Сіті resident.
const DIIA_STEP: &str = "payroll.diia_city_check";

/// The turnovers of the month that the annexes report:
/// * PDFO and military levy: Кт − Дт 641 / 642 (subconto «Податок») against 661 / 663 / 685 and the
///   other accounts the tax is withheld from (`WITHHELD_FROM`). A manual entry is included. A
///   «Виплата зарплати» is not an accrual: it withholds only from an advance of a fee paid before
///   its act, and the act names it as withheld from the advance in the month of the act;
/// * ESV: Кт − Дт 651 (ЄСВ) against any account but money.
///
/// Of the closing document, only the surcharges for a month in which a Дія Сіті resident does not
/// comply count ([`month_surcharge`]); the documents of the opening balances are not the accruals
/// of the month.
fn ledger_lines(ctx: &ReadCtx<'_>, org: &Id, span: &Span) -> Result<BTreeMap<String, Amount>> {
    let chart = ctx.chart()?;
    let taxes = tax_accounts(ctx, TAX_CODES)?;
    let items: BTreeMap<String, &str> = taxes
        .iter()
        .map(|(s, code)| (s.id().to_string(), *code))
        .collect();
    let mut out: BTreeMap<String, Amount> = TAX_CODES
        .iter()
        .map(|c| (c.to_string(), Amount::ZERO))
        .collect();
    let mut types: BTreeMap<Id, Option<String>> = BTreeMap::new();
    let under = |acc: &str, list: &[AnyAccount]| list.iter().any(|g| chart.is_under(acc, g.code()));
    for (settlement, code) in &taxes {
        let account = settlement.account();
        let entries = ctx.gl_entries(&EntryQuery {
            org: Some(*org),
            from: Some(span.from),
            to: Some(span.to),
            account: Some(account.into()),
            ..Default::default()
        })?;
        for e in entries {
            let t = match types.get(&e.recorder_id) {
                Some(t) => t.clone(),
                None => {
                    let t = ctx.document_opt(&e.recorder_id)?.map(|d| d.doc_type);
                    types.insert(e.recorder_id, t.clone());
                    t
                }
            };
            // saturate: an entry whose document is gone (deleted from the books) has no document type
            let t = t.unwrap_or_default();
            let g = &e.entry;
            if e.source == ADVANCE_CALC {
                continue;
            }
            if (t == engine::closing::MONTH_CLOSING
                && !month_surcharge(&e.source, &g.content, span))
                || t.starts_with("opening")
            {
                continue;
            }
            // A Дія Сіті resident pays the PDFO surcharge at its own expense (Дт 949 Кт 641).
            let surcharge = t == engine::closing::MONTH_CLOSING;
            let wage_tax = *code != tax::ESV_ITEM;
            if wage_tax && t == PAYMENT_DOC {
                continue;
            }
            for (acc, subs, other, credit) in [
                (&g.cr, &g.cr_sub, &g.dr, true),
                (&g.dr, &g.dr_sub, &g.cr, false),
            ] {
                if !chart.is_under(acc, account) {
                    continue;
                }
                let corresponds = if surcharge {
                    // The money accounts: the payment of a tax to the budget (Дт 641 / 642 / 651
                    // Кт 31) is not an accrual.
                    !under(other, acc::MONEY.members())
                } else if wage_tax {
                    under(other, WITHHELD_FROM)
                } else {
                    !under(other, acc::MONEY.members())
                };
                if !corresponds {
                    continue;
                }
                let of = chart
                    .get(acc)
                    .and_then(|a| a.subconto_index("tax"))
                    .and_then(|i| subs[i].clone());
                if of.as_ref().and_then(|v| items.get(v)) == Some(code) {
                    let v = out.entry(code.to_string()).or_default();
                    *v = if credit { *v + g.amount } else { *v - g.amount };
                }
            }
        }
    }
    out.insert(
        "dividends".to_string(),
        dividends_of_individuals(ctx, org, span)?,
    );
    Ok(out)
}

/// The tax calculation of the month (J0500111): the totals of 4ДФ and Д1.
const REPORT: FormSource = FormSource {
    code: "payroll_tax_calc",
    compute: report_lines,
};

/// The turnovers of 641 / 642 / 651 from the month's payroll documents.
const LEDGER: FormSource = FormSource {
    code: "payroll_ledger_64_65",
    compute: ledger_lines,
};

const CHECKS: &[LineCheck] = &[
    LineCheck::equal(
        "ПДФО",
        &[(
            1,
            Term::Lines {
                form: REPORT,
                lines: &["pdfo"],
            },
        )],
        &[(
            1,
            Term::Lines {
                form: LEDGER,
                lines: &["pdfo"],
            },
        )],
    )
    .named("додаток 4ДФ, графа 4а", "Кт 641 (ПДФО)"),
    LineCheck::equal(
        "військовий збір",
        &[(
            1,
            Term::Lines {
                form: REPORT,
                lines: &["military_levy"],
            },
        )],
        &[(
            1,
            Term::Lines {
                form: LEDGER,
                lines: &["military_levy"],
            },
        )],
    )
    .named("додаток 4ДФ, графа 5а", "Кт 642 (військовий збір)"),
    LineCheck::equal(
        "ЄСВ",
        &[(
            1,
            Term::Lines {
                form: REPORT,
                lines: &["esv"],
            },
        )],
        &[(
            1,
            Term::Lines {
                form: LEDGER,
                lines: &["esv"],
            },
        )],
    )
    .named("додаток Д1, графа 20", "Кт 651 (ЄСВ)"),
    LineCheck::equal(
        "дивіденди фізичним особам",
        &[(
            1,
            Term::Lines {
                form: REPORT,
                lines: &["dividends"],
            },
        )],
        &[(
            1,
            Term::Lines {
                form: LEDGER,
                lines: &["dividends"],
            },
        )],
    )
    .named(
        "додаток 4ДФ, ознака 109, графа 3а",
        "Кт 671 з Дт 44 (учасники — фізичні особи)",
    ),
];

fn message(b: &LineBreach<'_>) -> String {
    format!(
        "Податковий розрахунок за {}: {} ({}) — {} грн, а в обліку ({}) — {} грн (різниця {})",
        b.span.label,
        b.check.part,
        b.check.left_name,
        fmt_amount(b.left),
        b.check.right_name,
        fmt_amount(b.right),
        fmt_amount(b.difference),
    )
}

fn link(org: &Id, b: &LineBreach<'_>) -> Link {
    Link::Report {
        code: "payroll.tax_report".into(),
        params: std_params(org, b.span.from, b.span.to, json!({})),
    }
}

fn finish(f: Finding, b: &LineBreach<'_>) -> Finding {
    f.key(json!({"part": b.check.part, "month": b.span.to}))
        .details(json!({
            "part": b.check.part,
            "report": b.left,
            "ledger": b.right,
            "difference": b.difference,
            "period": b.span.from,
        }))
}

/// The months with posted payroll documents in the area.
fn spans(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<Span>> {
    let mut types: Vec<String> = ACCRUING.iter().map(|t| t.to_string()).collect();
    types.push(PAYMENT_DOC.to_string());
    let docs = ctx.read.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(types),
        from: area.from,
        to: area.to,
        status: Some(DocStatus::Posted),
        ascending: true,
        ..Default::default()
    })?;
    let mut months: Vec<Period> = docs.iter().map(|d| Period::of(d.date)).collect();
    // The months with dividends to individuals and with taxes withheld from them: their 4ДФ (ознака
    // 109) is due even without any payroll.
    let mut kinds: BTreeMap<String, bool> = BTreeMap::new();
    // The accounts of the PDFO and the military levy withheld from the dividends (their cards).
    let withheld: Vec<String> =
        tax_accounts(&ctx.read, &[tax::PDFO_ITEM, tax::MILITARY_LEVY_ITEM])?
            .into_iter()
            .map(|(s, _)| s.account().to_string())
            .collect();
    for e in ctx.read.gl_entries(&EntryQuery {
        org: Some(*org),
        from: area.from,
        to: area.to,
        account: Some(DIVIDENDS_ACCOUNT.into()),
        ..Default::default()
    })? {
        let g = &e.entry;
        let participant = if g.cr.starts_with(DIVIDENDS_ACCOUNT)
            && g.dr.starts_with(engine::acc::RETAINED_EARNINGS.code())
        {
            g.cr_sub[0].clone()
        } else if g.dr.starts_with(DIVIDENDS_ACCOUNT)
            && withheld.iter().any(|a| ctx.chart.is_under(&g.cr, a))
        {
            g.dr_sub[0].clone()
        } else {
            None
        };
        let Some(cp) = participant.filter(|s| !s.is_empty()) else {
            continue;
        };
        if is_individual(&ctx.read, &cp, &mut kinds)? {
            months.push(Period::of(e.moment.date));
        }
    }
    months.sort();
    months.dedup();
    Ok(months
        .into_iter()
        .filter(|p| in_area(area, *p))
        .map(Span::month)
        .collect())
}

/// `payroll.reports_match_ledger`.
pub const REPORTS_MATCH_LEDGER: FormLine = FormLine::new(
    REPORTS_MATCH_LEDGER_CODE,
    "Податковий розрахунок (4ДФ, Д1) відповідає оборотам рахунків 641, 642, 651 і дивідендам фізичним особам (671)",
    "Закон № 996-XIV ст. 11 ч. 1 (звітність — на підставі даних обліку); ПКУ пп. 49.18.1, п. 176.2 «б» (податковий розрахунок); Закон № 2464-VI ст. 6 ч. 2 п. 4 (звітність з ЄСВ); Порядок заповнення податкового розрахунку (наказ Мінфіну № 4 у ред. № 243, перевірити)",
    spans,
)
.checks(CHECKS)
.message(message)
.cause("Рядки розрахунку складаються з документів нарахування зарплати, актів ЦПХ, розрахунків з ФОП і документів «Нарахування дивідендів», а суми в обліку — з проводок за рахунками 641, 642, 651, 671: частину нарахувань не проведено або нараховано чи утримано ручною проводкою")
.fix("Звірте відомість податків із зарплати й нарахування дивідендів з картками рахунків 641, 642, 651, 671 за місяць; ручні проводки замініть документами нарахування (дивіденди — документом «Нарахування дивідендів»)")
.link(link)
.finish(finish)
.meta(|m: RuleMeta| {
    m.norm(Basis::verified("Закон № 996-XIV", "ст. 11 ч. 1", 2026, 4, 1))
        .also(Basis::verified("ПКУ", "п. 176.2 «б»", 2026, 11, 1))
        .also(Basis::new(
            "Порядок заповнення та подання податкового розрахунку (наказ Мінфіну від 13.01.2015 № 4)",
            "у ред. наказу № 243 (норму ще звіряємо)",
        ))
        .area("payroll")
        .level(Level::L4)
        // Gates the filing of the calculation (filling J0500111 / J0500110 refuses the export); the
        // findings on every accounting scenario and the 5 demo templates were triaged.
        .gate(Gate::Approve)
        .outcome(Outcome::Business)
        .since(SINCE)
        .cost(Cost::PerOrgPeriod)
        .registers(&[TAXES])
        .accounts(&engine::core_catalogs::tax_account_scope(&[acc::DIVIDENDS_PAYABLE.code()]))
        .legal_paths(ACCRUING)
});

/// The rule's findings for the month of a calculation being filed, with the outcome the registry
/// gives the rule (the template's filing gate) and the rule code (`regforms::Filled::filing`).
pub fn filing_problems(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<engine::invariants::Filing> {
    REPORTS_MATCH_LEDGER.filing(ctx, org, &Span::month(period))
}
