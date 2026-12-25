//! Closing step `payroll.diia_city_check` (order 28: it also posts the ESV surcharge to 23 / 91, so
//! it runs before the cost calculation 32–40). It computes the register
//! `payroll.diia_city_compliance` of a month, accrues the surcharges of a month that does not
//! comply and warns about the annual limit of the preferential income.

use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::Kind;
use kernel::CurAmount;

use crate::domain::text::fmt_amount;
use crate::payroll::documents::posting::{SubValues, entry, seeded};
use crate::payroll::domain::diia_decisions as decisions;
use crate::payroll::model::rates::Rates;
use crate::payroll::queries::diia::Transition;
use crate::payroll::queries::diia::compliance::{
    CARDS_DIGEST, CARDS_READ, MonthResult, clear_computed, compliance_mark, has_tax_debt,
    manual_compliance, month_compliance, tax_debt_mark,
};
use crate::payroll::queries::diia::limit::{before_start_notice, limit_control, limit_message};
use crate::payroll::queries::diia::surcharge::{esv_surcharge, pdfo_surcharges};
use crate::payroll::queries::diia::{group, *};
use crate::payroll::registers::diia_city_compliance::COMPLIANCE;
use crate::payroll::registers::diia_city_surcharge::SURCHARGES;
use crate::payroll::reports::diia_city_limit::LIMIT_REPORT;
use crate::payroll::rules::notices::PayrollClosingNotice as N;
use engine::notice::Notice;

/// The step has notices for only one rule of [`decisions::AVG_PAY_RULE`]: the average pay of 1 200
/// € by the accruals of the month. The rules by the payments have none (`diia_no_payments`,
/// `diia_avg_pay_accruals_only` and the warning «вважаємо виконаною за нарахуваннями»), because no
/// case could make them fire. A change of the rule must bring its notices with their cases.
const _: () = assert!(
    matches!(decisions::AVG_PAY_RULE, decisions::AvgPayRule::Accruals),
    "AVG_PAY_RULE: the notices of the rules by the payments are not in the catalogue"
);

/// The accounts the step posts to: the expense of the surcharge, the taxes (64, 65: the accounts of
/// the cards of the taxes) and the ЄСВ expenses by the employee (23, 91–93).
const POSTS_TO: &[&str] = &[
    decisions::SURCHARGE_EXPENSE_ACCOUNT,
    engine::core_catalogs::TAX_GROUP,
    engine::acc::PRODUCTION.code(),
    engine::acc::OVERHEADS.code(),
    engine::acc::ADMINISTRATIVE_EXPENSES.code(),
    engine::acc::SELLING_EXPENSES.code(),
    engine::core_catalogs::INSURANCE_GROUP,
];

/// Closing step `payroll.diia_city_check`.
pub struct DiiaCityCheck;

impl ClosingStep for DiiaCityCheck {
    // 2: the ESV surcharge takes the values of R from the cost address of the original accrual.
    fn version(&self) -> u32 {
        2
    }
    /// The accounting of a legal entity (Закон № 996-XIV ст. 2 ч. 1): not applicable to a ФОП.
    fn legal_entity_only(&self) -> bool {
        true
    }

    fn code(&self) -> &str {
        crate::payroll::queries::diia::compliance::DIIA_CITY_CHECK
    }

    fn label(&self) -> &str {
        "Перевірка вимог Дія Сіті"
    }

    /// The step posts the ESV surcharge to the expense account of the employee, also 23 / 91. The
    /// ESV of production workers is a production cost of the month (НП(С)БО 16 п. 11–15), so the
    /// step runs before the cost calculation 32–40, and therefore before `payroll.check` (60) and
    /// the closing of 9x to 79 (70). It also runs before `fuel.check` (29, mod-fuel).
    fn order(&self) -> u32 {
        28
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    /// The accounts of ПДФО and ЄСВ are those of the cards of the taxes: the groups
    /// 64 / 65.
    fn posts_to(&self) -> &[&str] {
        POSTS_TO
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        clear_computed(cx, org, period)?;
        Self::assess(cx.read(), org, period)
    }
}

impl DiiaCityCheck {
    /// The result of the step for month `period`, computed from the books without writing anything:
    /// the [`COMPLIANCE`] and [`SURCHARGES`] records that it writes, the entries of the surcharges
    /// and the diagnostics. The step writes it on behalf of the closing. The preliminary assessment
    /// of a month before its closing (`payroll.diiaCityCompliance.preview`) shows it without the
    /// entries: one rule serves both, so the preview and the closing on the same books give the
    /// same figures to the kopeck. The step clears its earlier records of the month first. This
    /// function reads only the manual record of the month and the records of earlier months.
    pub(crate) fn assess(ctx: ReadCtx<'_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let Some(regime) = month_regime(&ctx, org, period)? else {
            return Ok(StepOutcome::skipped());
        };
        let mut out = StepOutcome::default();
        if regime.defence_city {
            out.diagnostics.push(
                Notice::new(
                    N::DiiaDefenceCity,
                    format!(
                        "Резидент Дія Сіті одночасно має статус резидента Дефенс Сіті: за {} ПДФО 18 % і ЄСВ на загальних підставах, вимоги Дія Сіті не перевіряються",
                        period.label_ua()
                    ),
                )
                .cause("Закон № 4577-IX (з 05.10.2025): пп. 170.14¹.2 ПКУ і ч. 14¹ ст. 8 Закону № 2464-VI не застосовуються до резидента Дія Сіті, який одночасно має статус резидента Дефенс Сіті")
                .into(),
            );
            return Ok(out);
        }
        if !regime.preferential {
            out.diagnostics.push(
                Notice::new(
                    N::DiiaStatusMonth,
                    format!(
                        "Статус резидента Дія Сіті набуто {}: за {} ПДФО 18 % і ЄСВ на загальних підставах, пільгові ставки — з наступного місяця",
                        kernel::format_date_ua(regime.status_date),
                        period.label_ua()
                    ),
                )
                .cause("ПКУ пп. 170.14¹.2: ставка 5 % застосовується з місяця, наступного за місяцем набуття статусу резидента")
                .into(),
            );
            return Ok(out);
        }
        let c = month_compliance(&ctx, org, period)?;
        // The cards the result depends on, for the check of a closed month.
        let cards = c.cards.clone();
        if c.persons.is_empty() && c.paid.is_empty() {
            // The first month after the transition period checks the headcount even without
            // preferential income («продовжує не відповідати»).
            if regime.transition == Transition::FirstAfter {
                let chart = ctx.chart()?;
                let headcount_ok = match manual_compliance(&ctx, org, period)? {
                    Some(v) => compliance_mark(&v, "headcountOk")?,
                    None => None,
                }
                // saturate: a requirement not marked by hand takes the value the check computed.
                .unwrap_or(c.headcount_ok);
                let (tr_pdfo, tr_esv, tr_months) =
                    transition_followup(&ctx, &chart, org, period, headcount_ok, &mut out)?;
                if !tr_months.is_empty() {
                    out.movements.info(InfoWrite {
                        register: COMPLIANCE.into(),
                        org: Some(*org),
                        period: period.first_day(),
                        dims: Vec::new(),
                        value: json!({
                            "specialists": c.specialists.hundredths().normalize().to_string(),
                            "specialistsWhole": c.headcount.whole_total(),
                            "headcountOk": c.headcount_ok,
                            "transition": false,
                            "transitionSurcharge": tr_pdfo,
                            "transitionEsvSurcharge": tr_esv,
                            "transitionMonths": tr_months,
                        }),
                    });
                    return Ok(out);
                }
            }
            out.skipped = out.diagnostics.is_empty();
            return Ok(out);
        }
        // A manual record (data of Мінцифри) is read before the rate: it does not need one.
        let manual = manual_compliance(&ctx, org, period)?;
        let manual_flag = |k: &str| match &manual {
            Some(v) => compliance_mark(v, k),
            None => Ok(None),
        };
        let manual_avg = manual_flag("avgPayOk")?;
        // The accruals decide. The other rules have no notices, because a notice of the catalogue
        // needs a case where it fires. The assertion above the step keeps a changed rule from
        // compiling without them.
        let by_accruals = decisions::AVG_PAY_RULE == decisions::AvgPayRule::Accruals;
        let no_payments = c.no_payments() && decisions::NO_PAYMENTS_NOT_CHECKED && !by_accruals;
        let avg_ok = match manual_avg.or(c.avg_pay_ok) {
            Some(v) => v,
            // There are only payments of an earlier month and no preferential accrual, so there is
            // nothing to assess and nothing to surcharge.
            None if by_accruals && c.avg_unchecked() => {
                out.diagnostics.push(
                    Notice::new(
                        N::DiiaNoAccruals,
                        format!(
                            "За {} пільгових нарахувань спеціалістам немає (лише виплати за попередні місяці): вимогу щодо середньомісячної винагороди (п. 2 ч. 1 ст. 5 Закону № 1667-IX) не перевіряємо — донараховувати немає з чого",
                            period.label_ua()
                        ),
                    )
                    .into(),
                );
                true
            }
            // `AvgPayRule::Payments` only, which the assertion over the step rules out
            None if no_payments => true,
            None => {
                let first = kernel::format_date_ua(period.first_day());
                let text = format!(
                    "Курс євро НБУ на {first} не встановлено: відповідність вимогам Дія Сіті за {} не перевірено",
                    period.label_ua()
                );
                // Outside the transition period the month cannot be closed without the check: the
                // rates of PDFO and ESV of the month depend on it.
                out.diagnostics.push(if regime.transition.within() {
                    Notice::new(N::DiiaRateMissing, text).into()
                } else {
                    Notice::new(N::DiiaRateMissingBlocked, text)
                        .cause("Поза перехідним періодом за місяць невідповідності вимогам донараховуються ПДФО і ЄСВ (пп. 170.14¹.5 ПКУ, ч. 14¹ ст. 8 Закону № 2464-VI)")
                        .into()
                });
                return Ok(out);
            }
        };
        // saturate: a requirement not marked by hand takes the value the check computed.
        let headcount_ok = manual_flag("headcountOk")?.unwrap_or(c.headcount_ok);
        let compliant = avg_ok && (headcount_ok || regime.transition.within());
        // The minimum contribution also needs п. 10 ч. 2 ст. 5 (the accountant's mark of the tax
        // debt). The PDFO of 5 % does not: пп. 170.14¹.5 ПКУ names only п. 2, 3 ч. 1.
        let tax_debt = tax_debt_mark(&ctx, org, period)?.filter(|m| m.tax_debt);
        let result = MonthResult::of(compliant).with_tax_debt(tax_debt.is_some());
        if let Some(m) = &tax_debt {
            out.diagnostics.push(
                Notice::new(
                    N::DiiaTaxDebt,
                    format!(
                        "За {} позначено податковий борг понад 10 мінімальних заробітних плат довше 30 днів (п. 10 ч. 2 ст. 5 Закону № 1667-IX): мінімальний страховий внесок не застосовується — ЄСВ спеціалістів з фактичної бази; ставка ПДФО 5 % лишається. Підстава: {}",
                        period.label_ua(),
                        m.comment
                    ),
                )
                .cause("Ч. 14¹ абз. 1 ст. 8 Закону № 2464-VI дає мінімальний страховий внесок лише резиденту, який у календарному місяці відповідав вимогам п. 2, 3 ч. 1 і п. 10 ч. 2 ст. 5 Закону № 1667-IX; інакше — ч. 5 (ч. 13) ст. 8. Пп. 170.14¹.5 ПКУ (донарахування ПДФО) податкового боргу не називає")
                .into(),
            );
        }
        if let Some(v) = &manual {
            out.diagnostics.push(
                Notice::new(
                    N::DiiaManualCompliance,
                    format!(
                        "Відповідність вимогам Дія Сіті за {} встановлено вручну: {}",
                        period.label_ua(),
                        // saturate: the comment of a decision taken by hand shows empty if none is
                        // entered.
                        v.get("comment").and_then(Value::as_str).unwrap_or("")
                    ),
                )
                .into(),
            );
        }
        let eur = |a: CurAmount| fmt_amount(a.amount());
        let avg_text = match (c.avg_pay_eur, c.rate) {
            _ if c.paid_specialists == 0 && by_accruals => {
                "пільгових виплат у місяці немає".to_string()
            }
            _ if c.paid_specialists == 0 => {
                "не перевірено (пільгових виплат у місяці немає)".to_string()
            }
            (Some(a), Some(r)) => format!(
                "{} € ({} грн за курсом {} на {})",
                eur(a),
                fmt_amount(c.avg_pay),
                // The NBU format «48,9000» (`FxRate: Display`), not «48.9».
                r,
                kernel::format_date_ua(period.first_day())
            ),
            _ => format!("{} грн", fmt_amount(c.avg_pay)),
        };
        // The second average goes by the accruals of the month (the letter of Мінцифри).
        let accrued_text = match c.avg_accrued_eur {
            _ if c.accrued_specialists == 0 => "пільгових нарахувань немає".to_string(),
            Some(a) => format!("{} € ({} грн)", eur(a), fmt_amount(c.avg_accrued)),
            None => format!("{} грн", fmt_amount(c.avg_accrued)),
        };
        if by_accruals && manual_avg.is_none() && c.met_by_accruals_only() {
            // The accruals decide, the payments of the month are for reference.
            out.diagnostics.push(
                Notice::new(
                    N::DiiaAvgPayByAccruals,
                    format!(
                        "Середньомісячна винагорода спеціалістів за {}: за нарахуваннями — {accrued_text}, вимогу {} € виконано; за виплатами місяця — {avg_text} (довідково)",
                        period.label_ua(),
                        group(c.thresholds.min_avg_eur)
                    ),
                )
                .cause("Вимогу 1 200 € програма оцінює за нарахуваннями за місяць і особами, яким їх здійснено, — практика Мінцифри й ДПС; визначення п. 12 ч. 1 ст. 1 Закону № 1667-IX говорить про виплати, здійснені в місяці, тому число за виплатами показано довідково")
                .into(),
            );
        }
        if !avg_ok {
            let below = if by_accruals {
                // the accruals decide
                format!(
                    "Середньомісячна винагорода спеціалістів за {} за нарахуваннями — {accrued_text} — менша за {} € (п. 2 ч. 1 ст. 5 Закону № 1667-IX); за виплатами місяця — {avg_text} (довідково)",
                    period.label_ua(),
                    group(c.thresholds.min_avg_eur)
                )
            } else if c.paid_specialists == 0 {
                format!(
                    "За {} пільгових виплат спеціалістам немає, а середня за нарахуваннями — {accrued_text} — менша за {} €: вимогу п. 2 ч. 1 ст. 5 Закону № 1667-IX не виконано жодним із двох чисел",
                    period.label_ua(),
                    group(c.thresholds.min_avg_eur)
                )
            } else {
                format!(
                    "Середньомісячна винагорода спеціалістів за {} — {avg_text} менша за {} € (п. 2 ч. 1 ст. 5 Закону № 1667-IX)",
                    period.label_ua(),
                    group(c.thresholds.min_avg_eur)
                )
            };
            out.diagnostics.push(
                Notice::new(N::DiiaAvgPayBelow, below)
                .cause(if by_accruals {
                    format!(
                        "Пільгові нарахування місяця {} грн {} спеціаліст(ам); виплати місяця {} грн {} спеціаліст(ам) (до утримання податків); вимогу оцінено за нарахуваннями; вимога діє і в перехідний період",
                        fmt_amount(c.accrued_total),
                        c.accrued_specialists,
                        fmt_amount(c.pay_total),
                        c.paid_specialists
                    )
                } else {
                    format!(
                        "Пільгові виплати місяця {} грн {} спеціаліст(ам) (до утримання податків); за нарахуваннями — {accrued_text}; вимога діє і в перехідний період",
                        fmt_amount(c.pay_total),
                        c.paid_specialists
                    )
                })
                .into(),
            );
        }
        if !headcount_ok {
            let d = Notice::new(
                N::DiiaHeadcountBelow,
                format!(
                    "Середньооблікова кількість спеціалістів за {}: {} — менше за {} (п. 3 ч. 1 ст. 5 Закону № 1667-IX; у цілих одиницях за Інструкцією № 286)",
                    period.label_ua(),
                    c.headcount.text(),
                    c.thresholds.min_specialists
                ),
            );
            out.diagnostics.push(Diagnostic::from(if regime.transition.within() {
                d.cause("Перехідний період (рік набуття статусу за ч. 3 ст. 5 Закону № 1667-IX і наступний): вимога щодо кількості спеціалістів наслідків не має (пп. 170.14¹.6 ПКУ, абз. 4 ч. 14¹ ст. 8 Закону № 2464-VI); якщо її не виконано й після 31 грудня наступного року — донарахування за місяці невідповідності з останніх трьох")
            } else {
                d.cause("Поза перехідним періодом невиконання вимоги позбавляє пільгових ставок за місяць (пп. 170.14¹.5 ПКУ, ч. 14¹ ст. 8 Закону № 2464-VI)")
            }));
        }
        let chart = ctx.chart()?;
        let mut surcharge = Amount::ZERO;
        let mut esv_total = Amount::ZERO;
        let mut persons_json = Vec::new();
        if !result.esv_minimum {
            let reason = if compliant {
                Reason::TaxDebt
            } else {
                Reason::Month
            };
            let s = month_surcharges_post(&ctx, &chart, org, period, reason, true, &mut out)?;
            surcharge = s.pdfo;
            esv_total = s.esv;
            persons_json = s.persons;
            if surcharge.is_positive() {
                out.diagnostics.push(
                    Notice::new(
                        N::DiiaPdfoSurcharge,
                        format!(
                            "Вимоги Дія Сіті за {} не виконано: донараховано ПДФО {} грн за рахунок резидента ({})",
                            period.label_ua(),
                            fmt_amount(surcharge),
                            surcharge_entries_text(&ctx, &chart, org, period.last_day())?
                        ),
                    )
                    .cause("ПКУ пп. 170.14¹.5: за місяць невідповідності податковий агент самостійно нараховує і сплачує ПДФО за ставкою 18 % за вирахуванням утриманих 5 % з пільгових доходів спеціалістів (після ПСП); з працівників не утримується (тимчасово); у 4ДФ донарахований ПДФО — у графі 4а рядка особи з ознакою доходу 101 / 102")
                    .into(),
                );
            }
            if esv_total.is_positive() {
                out.diagnostics.push(
                    Notice::new(
                        N::DiiaEsvSurcharge,
                        format!(
                            "{}: донараховано ЄСВ {} грн з фактичної бази спеціалістів",
                            esv_why(compliant, period),
                            fmt_amount(esv_total)
                        ),
                    )
                    .cause("ч. 14¹ ст. 8 Закону № 2464-VI діє лише для резидента, який у календарному місяці відповідав вимогам п. 2, 3 ч. 1, п. 10 ч. 2 ст. 5 Закону № 1667-IX; інакше — ч. 5 (ч. 13) ст. 8: 22 % (8,41 %) з фактичної бази, з доведенням до мінімальної зарплати лише за основним місцем роботи за повний місяць")
                    .into(),
                );
            } else if esv_total.is_negative() {
                // The minimum contribution charged by the payroll is above the ordinary ESV.
                out.diagnostics.push(
                    Notice::new(
                        N::DiiaEsvStorno,
                        format!(
                            "{}: ЄСВ спеціалістів зменшено на {} грн — мінімальний страховий внесок замінено ЄСВ з фактичної бази",
                            esv_why(compliant, period),
                            fmt_amount(-esv_total)
                        ),
                    )
                    .cause("ч. 14¹ ст. 8 Закону № 2464-VI діє лише для резидента, який у календарному місяці відповідав вимогам п. 2, 3 ч. 1, п. 10 ч. 2 ст. 5 Закону № 1667-IX; інакше — ч. 5 (ч. 13) ст. 8: для роботи не за основним місцем і неповного місяця 22 % з фактичної бази без доведення до мінімальної зарплати (абз. 3 ч. 5 ст. 8)")
                    .into(),
                );
            }
        } else {
            out.diagnostics.push(Diagnostic::from(Notice::new(
                N::DiiaCompliant,
                format!(
                    "{} за {} виконано: {}, середньооблікова кількість спеціалістів {}{}",
                    if tax_debt.is_some() {
                        "Вимоги п. 2, 3 ч. 1 ст. 5 Закону № 1667-IX"
                    } else {
                        "Вимоги Дія Сіті"
                    },
                    period.label_ua(),
                    if by_accruals {
                        format!(
                            "середньомісячна винагорода за нарахуваннями {accrued_text}, за виплатами {avg_text} (довідково)"
                        )
                    } else {
                        format!(
                            "середньомісячна винагорода {avg_text}, за нарахуваннями {accrued_text}"
                        )
                    },
                    c.headcount.text(),
                    if regime.transition.within() && !headcount_ok {
                        " (перехідний період)"
                    } else {
                        ""
                    }
                ),
            )));
        }
        // At the end of the transition period, December warns and January surcharges.
        let (tr_pdfo, tr_esv, tr_months) = if regime.transition == Transition::LastMonth {
            let december = Met {
                avg_pay: avg_ok,
                headcount: headcount_ok,
            };
            transition_end_warning(&ctx, org, period, december, &mut out)?;
            (Amount::ZERO, Amount::ZERO, Vec::new())
        } else if regime.transition == Transition::FirstAfter {
            transition_followup(&ctx, &chart, org, period, headcount_ok, &mut out)?
        } else {
            (Amount::ZERO, Amount::ZERO, Vec::new())
        };
        if manual.is_none() {
            out.movements.info(InfoWrite {
                register: COMPLIANCE.into(),
                org: Some(*org),
                period: period.first_day(),
                dims: Vec::new(),
                value: json!({
                    "payTotal": c.pay_total,
                    "paidSpecialists": c.paid_specialists,
                    "specialists": c.specialists.hundredths().normalize().to_string(),
                    "specialistsWhole": c.headcount.whole_total(),
                    "eurRate": c.rate.map(|r| r.rate().decimal().normalize().to_string()),
                    "avgPayEur": c.avg_pay_eur.map(|a| a.amount().decimal().normalize().to_string()),
                    "accruedTotal": c.accrued_total,
                    "accruedSpecialists": c.accrued_specialists,
                    "avgAccruedEur": c.avg_accrued_eur.map(|a| a.amount().decimal().normalize().to_string()),
                    "avgPaidOk": c.reached.paid,
                    "avgAccruedOk": c.reached.accrued,
                    "avgPayOk": avg_ok,
                    "noPayments": no_payments,
                    "headcountOk": c.headcount_ok,
                    "transition": regime.transition.within(),
                    "compliant": compliant,
                    "taxDebtOk": tax_debt.is_none(),
                    "esvMinimum": result.esv_minimum,
                    "surcharge": surcharge,
                    "esvSurcharge": esv_total,
                    "transitionSurcharge": tr_pdfo,
                    "transitionEsvSurcharge": tr_esv,
                    "transitionMonths": tr_months,
                    "persons": persons_json,
                    // What the fingerprint of the closing does not see.
                    CARDS_DIGEST: cards.digest.clone(),
                    CARDS_READ: cards.codes.clone(),
                }),
            });
        }
        // The split of the surcharges by person for J0500111 (Д1, 4ДФ) also applies under a manual
        // record «вимоги не виконано», which keeps its own values, and to the ESV of the tax debt.
        if !result.esv_minimum && !persons_json.is_empty() {
            out.movements.info(InfoWrite {
                register: SURCHARGES.into(),
                org: Some(*org),
                period: period.first_day(),
                dims: Vec::new(),
                value: json!({
                    "surcharge": surcharge,
                    "esvSurcharge": esv_total,
                    "persons": persons_json,
                    CARDS_DIGEST: cards.digest.clone(),
                    CARDS_READ: cards.codes.clone(),
                }),
            });
        }
        // The annual limit (ПКУ пп. 170.14¹.3; a warning only).
        if let Some(limit) = limit_control(&ctx, org, period.last_day(), None, &[])? {
            let report = Link::Report {
                code: LIMIT_REPORT.into(),
                params: json!({"org": org, "date": period.last_day()}),
            };
            // The year began before the start of accounting and a specialist has no opening income:
            // the control is not whole.
            if let Some(n) = limit.before_start.as_ref().and_then(before_start_notice) {
                out.diagnostics.push(n.link(report.clone()).into());
            }
            for l in limit.lines.iter().filter(|l| l.excess.is_positive()) {
                out.diagnostics.push(
                    Notice::new(N::DiiaLimitExceeded, limit_message(&limit, l))
                        .link(report.clone())
                        .into(),
                );
            }
        }
        Ok(out)
    }
}

/// Why the step posts the surcharges of a month.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reason {
    /// The month does not comply (пп. 170.14¹.5 ПКУ, ч. 14¹ абз. 1 ст. 8 Закону № 2464-VI).
    Month,
    /// The transition period ended and January still has fewer than 9 specialists (абз. 2
    /// пп. 170.14¹.6, абз. 5 ч. 14¹).
    TransitionEnd,
    /// The month meets п. 2, 3 ч. 1 ст. 5 Закону № 1667-IX but is marked with the tax debt of п. 10
    /// ч. 2: only the ESV turns ordinary (ч. 14¹ абз. 1 ст. 8 Закону № 2464-VI), and the PDFO of 5
    /// % stands (пп. 170.14¹.5 ПКУ names only п. 2, 3 ч. 1).
    TaxDebt,
}

/// The start of the messages about the ESV surcharge of month `p`: either the requirements of п. 2,
/// 3 ч. 1 are not met, or the month only has the tax debt of п. 10 ч. 2 ст. 5.
fn esv_why(compliant: bool, p: Period) -> String {
    if compliant {
        format!(
            "За {} позначено податковий борг (п. 10 ч. 2 ст. 5 Закону № 1667-IX)",
            p.label_ua()
        )
    } else {
        format!("Вимоги Дія Сіті за {} не виконано", p.label_ua())
    }
}

/// The surcharges posted for one month.
struct Posted {
    pdfo: Amount,
    esv: Amount,
    /// Lines by person for the registers.
    persons: Vec<Value>,
}

/// The entries of the PDFO surcharge as the ledger writes them on `date`. The module posts Дт
/// [`decisions::SURCHARGE_EXPENSE_ACCOUNT`] Кт 641. Under the scheme «Класи 8 і 9» of the
/// accounting policy the core writes it on class 8 first, and the closing step writes it off at
/// once (Дт 84 Кт 641, Дт 899 Кт 84, Дт 949 Кт 899; Інструкція № 291, клас 8). So the diagnostic
/// names the account that the accountant finds in the ledger, not the one the module asked for.
fn surcharge_entries_text(
    ctx: &ReadCtx<'_>,
    chart: &Chart,
    org: &Id,
    date: Date,
) -> Result<String> {
    let dr = decisions::SURCHARGE_EXPENSE_ACCOUNT;
    // The account of the ПДФО settlements comes from its card.
    let pdfo = engine::core_catalogs::require_tax_settlement(
        ctx,
        crate::payroll::registers::payroll_taxes::tax::PDFO_ITEM,
    )?
    .account()
    .to_string();
    if !engine::costs::is_expense_by_element(dr, &pdfo)
        || !engine::costs::cost_scheme(ctx, org, date)?.keeps_class8()
    {
        return Ok(format!("Дт {dr} Кт {pdfo}"));
    }
    let item = seeded(ctx, ExpenseItem::CODE, decisions::SURCHARGE_EXPENSE_ITEM)?;
    let element = ctx
        .catalog_item_opt(&item)?
        .map(|i| {
            engine::typed::TypedRow::read(
                &i.data,
                engine::core_catalogs::ExpenseItemData::F.cost_element,
            )
        })
        .transpose()?
        .flatten()
        .map(|a| a.code().trim().to_string())
        .filter(|e| !e.is_empty());
    let class8 = engine::costs::class8_account(chart, dr, &pdfo, element.as_deref()).into_account();
    Ok(if engine::costs::class8_transit(ctx, org, date)? {
        let transit = engine::costs::TRANSIT_ACCOUNT;
        format!(
            "Дт {class8} Кт {pdfo}, далі Дт {transit} Кт {class8} і Дт {dr} Кт {transit} — схема витрат «Класи 8 і 9»"
        )
    } else {
        format!("Дт {class8} Кт {pdfo}, далі Дт {dr} Кт {class8} — схема витрат «Класи 8 і 9»")
    })
}

/// Computes the PDFO ([`pdfo_surcharges`]) and ESV ([`esv_surcharge`]) surcharges of month `m` and
/// posts them to `out`: Дт 949 Кт 641 and Дт 23/91/92/93 Кт 651. It posts the PDFO unless the month
/// only has the tax debt ([`Reason::TaxDebt`]), and the ESV when `esv` is set (the end of the
/// transition period does not add the ESV of a month whose own closing already brought it to the
/// ordinary one for the tax debt).
fn month_surcharges_post(
    ctx: &ReadCtx<'_>,
    chart: &Chart,
    org: &Id,
    m: Period,
    reason: Reason,
    esv: bool,
    out: &mut StepOutcome,
) -> Result<Posted> {
    let rates = Rates::of_month(ctx, org, m)?;
    // saturate: a rate not set for the regime: the general rate of PDFO
    let diia_rate = rates.diia_pdfo_rate.unwrap_or(rates.pdfo_rate);
    let mut pdfo = pdfo_surcharges(ctx, org, m, &rates)?;
    if reason == Reason::TaxDebt {
        // The persons stay, because the ESV lines of Д1 go by them.
        for line in pdfo.values_mut() {
            line.2 = Amount::ZERO;
        }
    }
    let (esv_entries, esv_lines) = if esv {
        esv_surcharge(ctx, org, m, reason != Reason::TransitionEnd)?
    } else {
        Default::default()
    };
    let mut total = Amount::ZERO;
    let mut base_total = Amount::ZERO;
    let mut persons = Vec::new();
    for (key, (p, base, s)) in &pdfo {
        total += *s;
        base_total += *base;
        persons.push(json!({
            "employee": p.employee,
            "base": p.amount,
            "baseAfterPsp": base,
            "surcharge": s,
            // saturate: a person with no ESV line of the surcharge (no ESV on it) has an ESV
            // surcharge of 0.
            "esvSurcharge": esv_lines.get(key).map_or(Amount::ZERO, |l| l.0),
            "esvBase": esv_lines.get(key).map(|l| l.1),
        }));
    }
    if total.is_positive() {
        let item = seeded(ctx, ExpenseItem::CODE, decisions::SURCHARGE_EXPENSE_ITEM)?;
        // The item «ПДФО» of the catalog «Податки» and the account of its settlements (its card).
        let pdfo = engine::core_catalogs::require_tax_settlement(
            ctx,
            crate::payroll::registers::payroll_taxes::tax::PDFO_ITEM,
        )?;
        let tax = pdfo.id();
        let why = match reason {
            Reason::Month | Reason::TaxDebt => "пп. 170.14¹.5 ПКУ",
            Reason::TransitionEnd => {
                "перехідний період закінчився, а в січні вимогу щодо 9 спеціалістів і далі не виконано (абз. 2 пп. 170.14¹.6 ПКУ)"
            }
        };
        out.movements.entry(entry(
            chart,
            decisions::SURCHARGE_EXPENSE_ACCOUNT,
            &SubValues {
                expense_item: Some(item),
                ..Default::default()
            },
            pdfo.account(),
            &SubValues {
                tax: Some(tax),
                ..Default::default()
            },
            total,
            format!(
                "Донарахування ПДФО (Дія Сіті) за {}: {} % з пільгових доходів спеціалістів після ПСП {} грн за вирахуванням утриманих {} % за рахунок резидента ({why})",
                m.label_ua(),
                ::print::format::decimal(rates.pdfo_rate.value(), 0, 4),
                fmt_amount(base_total),
                ::print::format::decimal(diia_rate.value(), 0, 4),
            ),
        )?);
    }
    // The ESV of the month follows the ordinary rules (ч. 14¹ абз. 1, ч. 5, 13 ст. 8 Закону
    // № 2464-VI; a provisional decision).
    let esv_item = seeded(ctx, ExpenseItem::CODE, "esv")?;
    let esv = engine::core_catalogs::require_tax_settlement(
        ctx,
        crate::payroll::registers::payroll_taxes::tax::ESV_ITEM,
    )?;
    let tax_esv = esv.id();
    let mut esv_total = Amount::ZERO;
    // The surcharge goes to the accounts and cost objects of the original accrual (the division and
    // the values of R of the place).
    for (place, amount) in &esv_entries {
        esv_total += *amount;
        out.movements.entry(entry(
            chart,
            &place.account,
            &SubValues {
                expense_item: Some(esv_item),
                division: place.division,
                dims: place.dims.clone(),
                ..Default::default()
            },
            esv.account(),
            &SubValues {
                tax: Some(tax_esv),
                ..Default::default()
            },
            *amount,
            match reason {
                Reason::Month => format!(
                    "{} ЄСВ (Дія Сіті) за {}: вимоги не виконано — ЄСВ за ч. 5 ст. 8 замість мінімального внеску (ч. 14¹, ч. 5 ст. 8 Закону № 2464-VI)",
                    if amount.is_negative() { "Сторно" } else { "Донарахування" },
                    m.label_ua()
                ),
                Reason::TaxDebt => format!(
                    "{} ЄСВ (Дія Сіті) за {}: податковий борг понад 10 мінімальних заробітних плат довше 30 днів (п. 10 ч. 2 ст. 5 Закону № 1667-IX) — ЄСВ за ч. 5 ст. 8 замість мінімального внеску (ч. 14¹, ч. 5 ст. 8 Закону № 2464-VI)",
                    if amount.is_negative() { "Сторно" } else { "Донарахування" },
                    m.label_ua()
                ),
                Reason::TransitionEnd => format!(
                    "Донарахування ЄСВ (Дія Сіті) за {}: перехідний період закінчився, а в січні вимогу щодо 9 спеціалістів і далі не виконано — ЄСВ з фактичної бази за вирахуванням сплаченого (абз. 5 ч. 14¹ ст. 8 Закону № 2464-VI)",
                    m.label_ua()
                ),
            },
        )?);
    }
    Ok(Posted {
        pdfo: total,
        esv: esv_total,
        persons,
    })
}

/// The two requirements of a month the end of the transition period looks at:
/// the average pay of 1 200 € and the 9 specialists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Met {
    avg_pay: bool,
    headcount: bool,
}

/// Of the last three months of the transition period (October–December of `dec`'s year), those that
/// met the requirement of 1 200 € but not that of 9 specialists (a month that failed 1 200 € got
/// its surcharge from its own closing). `dec_flags` holds the flags of December while it is being
/// closed.
fn transition_failed_months(
    ctx: &ReadCtx<'_>,
    org: &Id,
    dec: Period,
    dec_flags: Option<Met>,
) -> Result<Vec<Period>> {
    let mut out = Vec::new();
    for m in [dec.prev().prev(), dec.prev(), dec] {
        let met = match dec_flags {
            Some(f) if m == dec => f,
            _ => month_flags(ctx, org, m)?,
        };
        if met.avg_pay && !met.headcount {
            out.push(m);
        }
    }
    Ok(out)
}

/// December is the last month of the transition period. There is no surcharge yet, because whether
/// the resident «продовжує не відповідати» is known only after 31 December. A warning names the
/// months that the closing of January will surcharge if the requirement of 9 specialists is not met
/// then.
fn transition_end_warning(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
    december: Met,
    out: &mut StepOutcome,
) -> Result<()> {
    let months = transition_failed_months(ctx, org, period, Some(december))?;
    if months.is_empty() {
        return Ok(());
    }
    out.diagnostics.push(
        Notice::new(
            N::DiiaTransitionEnd,
            format!(
                "Перехідний період закінчується {}, а вимогу щодо кількості спеціалістів не виконано за {}: якщо й за {} середньооблікова кількість буде менша за 9, закриття січня донарахує ПДФО і ЄСВ за ці місяці",
                kernel::format_date_ua(period.last_day()),
                months.iter().map(|p| p.label_ua()).collect::<Vec<_>>().join(", "),
                period.next().label_ua()
            ),
        )
        .cause("Абз. 2 пп. 170.14¹.6 ПКУ, абз. 5 ч. 14¹ ст. 8 Закону № 2464-VI: донараховує резидент, який «після настання терміну … продовжує не відповідати» вимозі щодо 9 спеціалістів, — стан перевіряється після 31 грудня, у січні")
        .into(),
    );
    Ok(())
}

/// January after the transition period. If the resident still does not meet the requirement of 9
/// specialists (`headcount_ok` of January), posts the surcharges of the months among the last three
/// of the transition period that did not meet it: Дт 949 Кт 641 and Дт 23/91/92/93 Кт 651, dated by
/// the closing of January. Returns the totals and the lines by month.
fn transition_followup(
    ctx: &ReadCtx<'_>,
    chart: &Chart,
    org: &Id,
    period: Period,
    headcount_ok: bool,
    out: &mut StepOutcome,
) -> Result<(Amount, Amount, Vec<Value>)> {
    let dec = period.prev();
    let months = transition_failed_months(ctx, org, dec, None)?;
    let (mut tr_pdfo, mut tr_esv) = (Amount::ZERO, Amount::ZERO);
    let mut tr_months = Vec::new();
    if months.is_empty() {
        return Ok((tr_pdfo, tr_esv, tr_months));
    }
    let labels = months
        .iter()
        .map(|p| p.label_ua())
        .collect::<Vec<_>>()
        .join(", ");
    if headcount_ok {
        out.diagnostics.push(
            Notice::new(
                N::DiiaTransitionMet,
                format!(
                    "Перехідний період закінчився {}; за {} вимогу щодо кількості спеціалістів виконано — донарахувань за {labels} немає",
                    kernel::format_date_ua(dec.last_day()),
                    period.label_ua()
                ),
            )
            .cause("Абз. 2 пп. 170.14¹.6 ПКУ, абз. 5 ч. 14¹ ст. 8 Закону № 2464-VI: донараховує лише резидент, який після закінчення перехідного періоду «продовжує не відповідати» вимозі")
            .into(),
        );
        return Ok((tr_pdfo, tr_esv, tr_months));
    }
    for m in months {
        // A month marked with the tax debt was brought to the ordinary ESV by its own closing, so
        // there is no minimum contribution «сплачений … за такі звітні періоди».
        let esv = !has_tax_debt(ctx, org, m)?;
        let s = month_surcharges_post(ctx, chart, org, m, Reason::TransitionEnd, esv, out)?;
        if s.pdfo.is_zero() && s.esv.is_zero() {
            continue;
        }
        tr_pdfo += s.pdfo;
        tr_esv += s.esv;
        tr_months.push(json!({"period": m, "surcharge": s.pdfo, "esvSurcharge": s.esv}));
    }
    if !tr_months.is_empty() {
        out.diagnostics.push(
            Notice::new(
                N::DiiaTransitionSurcharge,
                format!(
                    "Перехідний період закінчився {}, а за {} вимогу щодо кількості спеціалістів і далі не виконано: донараховано ПДФО {} грн ({}) і ЄСВ {} грн за місяці невідповідності {labels}",
                    kernel::format_date_ua(dec.last_day()),
                    period.label_ua(),
                    fmt_amount(tr_pdfo),
                    surcharge_entries_text(ctx, chart, org, period.last_day())?,
                    fmt_amount(tr_esv)
                ),
            )
            .cause("Абз. 2 пп. 170.14¹.6 ПКУ, абз. 5 ч. 14¹ ст. 8 Закону № 2464-VI: резидент за ч. 3 ст. 5 Закону № 1667-IX, який після 31 грудня наступного року «продовжує не відповідати» вимозі щодо 9 спеціалістів, за свій рахунок донараховує ПДФО 18 % і ЄСВ 22 % за місяці невідповідності в межах останніх трьох місяців, за вирахуванням сплаченого; обов'язок виникає в січні; уточнюючі розрахунки J0500111 за жовтень–грудень програма не формує")
            .into(),
        );
    }
    Ok((tr_pdfo, tr_esv, tr_months))
}

/// The flags `(avgPayOk, headcountOk)` of an earlier month: from its record of
/// `payroll.diia_city_compliance` (manual or computed by the closing), or computed now if there is
/// none. A month without a known average (no rate, no payment) counts as meeting the requirement of
/// 1 200 €.
fn month_flags(ctx: &ReadCtx<'_>, org: &Id, m: Period) -> Result<Met> {
    if let Some(r) = ctx
        .slice_last(COMPLIANCE, Some(org), m.first_day(), &[])?
        .filter(|r| r.period == m.first_day())
    {
        let flag = |k: &str| compliance_mark(&r.value, k);
        return Ok(Met {
            avg_pay: flag("avgPayOk")?.is_none_or(|b| b),
            headcount: flag("headcountOk")?.is_none_or(|b| b),
        });
    }
    if !month_regime(ctx, org, m)?.is_some_and(|r| r.preferential) {
        return Ok(Met {
            avg_pay: true,
            headcount: true,
        });
    }
    let c = month_compliance(ctx, org, m)?;
    Ok(Met {
        avg_pay: c.avg_pay_ok.is_none_or(|b| b),
        headcount: c.headcount_ok,
    })
}
