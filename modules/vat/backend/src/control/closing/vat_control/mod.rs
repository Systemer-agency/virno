//! The closing step `vat.control` (order 50): the diagnostics of the VAT controls of a month
//! (see [`crate::control`]).

mod checks;

use crate::invoices::documents::tax_adjustment::TaxAdjustmentHeader;
use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::{AnyDocRef, TypedRow};
use engine::{Gate, RuleScope};

use checks::{control_diagnostics, filed_differs};

use crate::control::queries::ratios::{
    ContractControl, adjustment_expected, compute, credit_at_risk, key_label,
};
use crate::invoices::documents::{INCOMING, INCOMING_ADJUSTMENT, TAX_INVOICE};
use crate::invoices::registers::erpn::simulator::{
    issued_documents, penalty_forecast, status_line,
};
use crate::invoices::registers::erpn::{self, ErpnStatus, Submitted};
use crate::model::rates::{money, ua_date};
use crate::rules::notices::VatNotice;
use crate::vat_return::queries::declaration::line15::InvoiceTerm;
use engine::notice::Notice;

/// Diagnostics of the VAT controls for a period as of `today`.
pub fn diagnostics(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
    today: NaiveDate,
) -> Result<(Vec<Diagnostic>, bool)> {
    let mut out = Vec::new();
    let controls = compute(ctx, org, period)?;
    let docs = issued_documents(ctx, org, period.first_day(), period.last_day())?;
    let incoming = ctx.document_exists(&DocFilter {
        org: Some(*org),
        types: Some(vec![INCOMING.into(), INCOMING_ADJUSTMENT.into()]),
        from: Some(period.first_day()),
        to: Some(period.last_day()),
        include_deleted: Some(false),
        ..Default::default()
    })?;
    let risk = credit_at_risk(ctx, org, period)?;
    let expected = adjustment_expected(ctx, org, period)?;
    let extra = control_diagnostics(ctx, org, period)?;
    let active = controls.iter().any(|c| {
        *c != ContractControl {
            key: c.key,
            ..Default::default()
        }
    }) || !docs.is_empty()
        || incoming
        || !risk.is_empty()
        || !expected.is_empty()
        || !extra.is_empty();
    if !active {
        return Ok((out, false));
    }
    // The coverage of the first event by the tax invoices and of its decreases by the adjustments
    // are the registry rules `vat.invoices_cover_first_event` and `vat.adjustments_cover_decreases`
    // (one check, one rule), as is the balance of 643 (`vat.pending_liabilities_match_643`). The
    // step adds their findings.
    for d in &docs {
        let what = if d.doc_type == TAX_INVOICE {
            "Податкова накладна"
        } else {
            "Розрахунок коригування"
        };
        let rec = erpn::submission(ctx, &d.id)?;
        if !d.is_posted() {
            // The rule `vat.registered_is_posted` checks a document that ЄРПН holds and that is
            // unposted.
            if !rec.as_ref().is_some_and(|r| r.status.freezes_document()) {
                out.push(Diagnostic::from(
                    Notice::new(
                        VatNotice::InvoiceNotPosted,
                        format!(
                            "{what} {} від {}: документ не проведено",
                            d.number,
                            ua_date(d.date)
                        ),
                    )
                    .cause("Документ збережено як чернетку")
                    .link(Link::Document { id: d.id }),
                ));
            }
            continue;
        }
        let line = status_line(ctx, d, today)?;
        match line.status {
            ErpnStatus::Registered | ErpnStatus::AwaitingBuyer => {}
            ErpnStatus::Suspended => out.push(
                Diagnostic::from(Notice::new(
                    VatNotice::RegistrationSuspended,
                    format!(
                        "Реєстрацію документа {} від {} зупинено",
                        d.number,
                        ua_date(d.date)
                    ),
                ))
                // saturate: a line without a reason gives no cause
                .cause(line.reason.clone().unwrap_or_default())
                .link(Link::Document { id: d.id }),
            ),
            // Квитанція про неприйняття: the document is not registered, the reason is in the
            // receipt; it is corrected and submitted again within the deadline (ПКУ п. 201.10;
            // Порядок ведення ЄРПН, ПКМУ від 29.12.2010 № 1246) (unverified: the item).
            ErpnStatus::Rejected => {
                let (last_day, max_days) =
                    crate::invoices::registers::erpn::simulator::final_registration_day(ctx, d)?;
                let fix = if let Some(max_days) = max_days
                    && today > last_day
                {
                    format!(
                        "Граничний строк реєстрації ({max_days} днів з дати складання) минув: повторно документ не подати"
                    )
                } else if line.days_late > 0 {
                    "Виправте документ і подайте його на реєстрацію повторно якнайшвидше: штраф зростає зі строком прострочення".to_string()
                } else {
                    format!(
                        "Виправте документ і подайте його на реєстрацію повторно до {}",
                        ua_date(line.deadline)
                    )
                };
                // A receipt records a fact of its date: if an adjustment was rejected because its
                // tax invoice was not registered, that stays in the receipt after the invoice is
                // registered. Say so instead of repeating it as the present state.
                let rec = erpn::submission(ctx, &d.id)?;
                let adjusted = d
                    .header
                    .read(TaxAdjustmentHeader::F.tax_invoice)?
                    .map(|r| r.id());
                let cured = match (d.doc_type == TAX_INVOICE, adjusted) {
                    (false, Some(ti_id)) => match (erpn::submission(ctx, &ti_id)?, &rec) {
                        (Some(ti_rec), Some(rec))
                            if ti_rec.status == Submitted::Registered
                                && ti_rec
                                    .registered_at
                                    .is_some_and(|on| on >= rec.submitted_at) =>
                        {
                            let ti = ctx.document(&ti_id)?;
                            Some(format!(
                                "Податкову накладну {} від {} відтоді зареєстровано ({}): ця причина вже усунена",
                                ti.number,
                                ua_date(ti.date),
                                // saturate: an invoice not registered yet is dated by its submission
                                ua_date(ti_rec.registered_at.unwrap_or(rec.submitted_at))
                            ))
                        }
                        _ => None,
                    },
                    _ => None,
                };
                let receipt_of = |reason: &str| match &rec {
                    Some(r) => format!(
                        "Квитанція від {}: {}",
                        ua_date(r.submitted_at),
                        reason.trim_end_matches('.')
                    ),
                    None => reason.to_string(),
                };
                let fix = match &cured {
                    Some(_) if today <= last_day => {
                        "Подайте розрахунок коригування на реєстрацію повторно (Реєстр ПН, F7)"
                            .to_string()
                    }
                    _ => fix,
                };
                let cause = match &line.reason {
                    Some(reason) if cured.is_some() => format!(
                        "{}. {}",
                        receipt_of(reason),
                        // saturate: nothing cured: no text
                        cured.clone().unwrap_or_default()
                    ),
                    Some(reason) if line.days_late > 0 => format!(
                        "{reason}. Строк реєстрації минув {} (прострочення {} дн.), {}: {}",
                        ua_date(line.deadline),
                        line.days_late,
                        penalty_forecast(line.penalty_basis.as_deref()),
                        money(line.penalty)
                    ),
                    Some(reason) => reason.clone(),
                    None => "Реєстр не прийняв документ: причину наведено в квитанції".to_string(),
                };
                out.push(Diagnostic::from(
                    Notice::new(
                        VatNotice::RegistrationRefused,
                        format!(
                            "{what} {} від {} {} до реєстрації в ЄРПН",
                            d.number,
                            ua_date(d.date),
                            if d.doc_type == TAX_INVOICE {
                                "не прийнята"
                            } else {
                                "не прийнятий"
                            }
                        ),
                    )
                    .cause(format!("{cause}. {fix}"))
                    .link(Link::Document { id: d.id }),
                ));
            }
            // The rule `vat.registration_in_term` checks a passed deadline.
            _ if line.days_late > 0 => {}
            _ => out.push(Diagnostic::from(
                Notice::new(
                    VatNotice::RegistrationPending,
                    format!(
                        "{what} {} від {} очікує реєстрації в ЄРПН до {}",
                        d.number,
                        ua_date(d.date),
                        ua_date(line.deadline)
                    ),
                )
                .link(Link::Document { id: d.id }),
            )),
        }
    }
    for (key, cover, registered) in risk {
        out.push(
            Diagnostic::from(Notice::new(VatNotice::CreditAtRisk, format!(
                    "Податковий кредит під ризиком: за {} перша подія закупівель {}, зареєстровано вхідних ПН на {}",
                    key_label(ctx, key)?,
                    money(cover),
                    money(registered)
                ),
            )
            .cause("Постачальник ще не зареєстрував податкову накладну або її не внесено в облік")),
        );
    }
    for (key, cover, registered) in expected {
        // Finds the tax invoices whose adjustment can no longer be registered (п. 192.1 абз. 2
        // ПКУ): for them the advice to get the supplier's adjustment cannot be followed.
        let (terms, without_invoice) =
            crate::vat_return::queries::declaration::line15::outstanding_terms(
                ctx, org, key, period,
            )?;
        // The refunds past the term that the liabilities of п. 198.5 ПКУ compensate wait for no
        // adjustment; the check of their tax invoice «на себе» is below.
        if !without_invoice
            && !terms.is_empty()
            && terms.iter().all(|t| t.late() && t.refund && t.self_invoice)
        {
            continue;
        }
        let (cause, fix) = expected_advice(registered - cover, &terms, without_invoice, today);
        out.push(
            Diagnostic::from(Notice::new(VatNotice::CreditAdjustmentExpected, format!(
                    "Очікується РК постачальника: за {} зареєстровано вхідних ПН і РК на {}, а перша подія закупівель — {}",
                    key_label(ctx, key)?,
                    money(registered),
                    money(cover)
                ),
            )
            .cause(format!("{cause}. {fix}"))),
        );
    }
    // A receipt at a rate other than that of the tax invoice on the advance: the sums with VAT
    // agree but the VAT does not (1 000,00 credited, 392,52 of the goods), so going by the VAT, the
    // supplier's adjustment with code 104 is expected.
    for r in crate::vat_return::queries::declaration::line15::return_credit(ctx, org, period)? {
        let vat = r.nomenclature_vat();
        if !vat.is_positive() {
            continue;
        }
        out.push(
            Diagnostic::from(Notice::new(VatNotice::CreditAdjustmentExpected, format!(
                    "Очікується РК постачальника з кодом 104: за {} податковий кредит за ПН на аванс перевищує ПДВ отриманого товару на {} — товар надійшов за іншою ставкою, ніж ПН на аванс",
                    key_label(ctx, r.key)?,
                    money(vat)
                ),
            )
            .cause(format!(
                "Податковий кредит зменшено на {} рядком 15 у місяці надходження на підставі бухгалтерської довідки (пп. «б» пп. 192.1.1 ПКУ; тимчасове рішення, правило уточнюється); РК постачальника зі зміною номенклатури ще не зареєстровано",
                money(vat)
            ))),
        );
    }
    out.extend(refund_self_invoice_missing(ctx, org, period)?);
    out.extend(extra);
    out.extend(filed_differs(ctx, org, period)?);
    Ok((out, true))
}

/// The option `SELF_INVOICE`: finds a refund of a prepayment in the month, past the term of the
/// supplier's tax invoice on the advance (п. 192.1 абз. 2 ПКУ), whose liabilities by the mechanism
/// of п. 198.5 ПКУ have no consolidated tax invoice «на себе» yet. The liability is on 641, line
/// 4.1 of the return waits for the invoice («Сформувати ПН»), and the invoice is to be registered
/// within the term of п. 201.10 ПКУ.
fn refund_self_invoice_missing(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<Vec<Diagnostic>> {
    use crate::model::reasons::ReasonType;
    let mut out = Vec::new();
    for (key, part) in
        crate::vat_return::queries::declaration::line15::self_invoice_parts(ctx, org, period)?
    {
        let drawn = crate::invoices::documents::generator::existing_for(
            ctx,
            org,
            TAX_INVOICE,
            &AnyDocRef(part.recorder),
        )?
        .into_iter()
        .map(|d| {
            d.header
                .read(crate::invoices::documents::tax_invoice::TaxInvoiceHeader::F.reason_type)
        })
        .collect::<Result<Vec<_>>>()?
        .contains(&Some(ReasonType::NonBusinessUse));
        if drawn {
            continue;
        }
        let invoice = match ctx.document_opt(&part.registration)? {
            Some(d) => format!(
                "ПН № {} від {}",
                // Required by a posted registration (`validate`).
                d.header.read_req(
                    crate::invoices::documents::incoming_tax_invoice::IncomingTaxInvoiceHeader::F
                        .supplier_number
                )?,
                ua_date(crate::invoices::documents::incoming_tax_invoice::drawn_on(
                    &d
                )?)
            ),
            None => "ПН на аванс".to_string(),
        };
        out.push(
            Diagnostic::from(Notice::new(VatNotice::RefundSelfInvoiceMissing, format!(
                    "Не складено ПН за поверненням передоплати: {}, {invoice} — зобов'язання за механізмом п. 198.5 ПКУ: база {}, ПДВ {}",
                    key_label(ctx, key)?,
                    money(part.base),
                    money(part.vat)
                ),
            )
            .cause(format!(
                "{invoice} складена понад 1095 днів тому, розрахунок коригування до неї вже не зареєструвати (п. 192.1 ПКУ): за обліковою політикою кредит компенсують зобов'язання за механізмом п. 198.5 ПКУ (ЗІР 101.15 № 41571), рядок 4.1 декларації. «Сформувати ПН» за {}: зведена ПН «на себе» з типом причини 13 останнім днем місяця, зареєструйте її в ЄРПН",
                period.label_ua()
            ))
            .link(Link::Document { id: part.recorder })),
        );
    }
    Ok(out)
}

/// The cause and the fix of `vat.credit_adjustment_expected` for an excess of the registered credit
/// over the first event. The supplier's adjustment is asked for the tax invoices it can still be
/// registered to (with its last day when the ordinary deadline would fall after it). For those
/// whose term of registration (п. 192.1 абз. 2 ПКУ) passed by `today`, the program says the
/// adjustment will not come and line 15 has already reduced the credit, adding the position of the
/// tax authority when the return itself came after the term.
fn expected_advice(
    excess: Amount,
    terms: &[InvoiceTerm],
    without_invoice: bool,
    today: NaiveDate,
) -> (String, String) {
    let mut cause = format!(
        "Після повернення товарів постачальнику або повернення ним авансу податковий кредит зменшується на {} (з ПДВ): у декларації — рядком 15 у місяці повернення, навіть без РК (пп. «б» пп. 192.1.1 ПКУ); РК постачальника потрібен для обліку на рахунку 641",
        money(excess)
    );
    let ask = "Отримайте від постачальника РК на зменшення, зареєструйте його в ЄРПН і проведіть документ «Вхідний розрахунок коригування»";
    let labels = |ts: &[&InvoiceTerm]| ts.iter().map(|t| t.label()).collect::<Vec<_>>().join(", ");
    let (closed, open): (Vec<&InvoiceTerm>, Vec<&InvoiceTerm>) =
        terms.iter().partition(|t| t.last_day < today);
    let Some(first) = closed.first() else {
        let limits: Vec<String> = open
            .iter()
            .filter(|t| t.short())
            .map(|t| t.short_warning())
            .collect();
        return if limits.is_empty() {
            (cause, ask.to_string())
        } else {
            (cause, format!("{ask}. {}", limits.join("; ")))
        };
    };
    cause.push_str(&format!(
        ". РК до {} уже не зареєструвати: минуло {} днів з дати складання (п. 192.1 абз. 2 ПКУ)",
        closed
            .iter()
            .map(|t| format!("{} (останній день — {})", t.label(), ua_date(t.last_day)))
            .collect::<Vec<_>>()
            .join(", "),
        first.max_days_text()
    ));
    let mut fix: Vec<String> = Vec::new();
    // The returns after the term: the position of the tax authority.
    let late: Vec<&InvoiceTerm> = closed
        .iter()
        .copied()
        .filter(|t| t.late() && !(t.refund && t.self_invoice))
        .collect();
    // A refund compensated by the liabilities of п. 198.5 ПКУ.
    let compensated: Vec<&InvoiceTerm> = closed
        .iter()
        .copied()
        .filter(|t| t.late() && t.refund && t.self_invoice)
        .collect();
    if !compensated.is_empty() {
        fix.push(format!(
            "Розрахунку коригування до {} не буде: повернення передоплати — після граничного строку; кредит компенсують зобов'язання за механізмом п. 198.5 ПКУ — зведена ПН «на себе» з типом причини 13 («Сформувати ПН», рядок 4.1; ЗІР 101.15 № 41571)",
            labels(&compensated)
        ));
    }
    if !late.is_empty() {
        let mut authority: Vec<String> = Vec::new();
        for t in &late {
            let a = if t.refund {
                "ДПС радить інше: зобов'язання й податкова накладна за механізмом п. 198.5 ПКУ (ЗІР 101.15 № 41571)"
            } else {
                "ДПС вважає таке повернення постачанням покупця — потрібна податкова накладна на постачальника (ЗІР 101.15 № 44888); без неї можливий штраф 50 % суми ПДВ (п. 120-1.2 ПКУ)"
            };
            if !authority.iter().any(|x| x == a) {
                authority.push(a.to_string());
            }
        }
        fix.push(format!(
            "Розрахунку коригування до {} не буде: повернення — після граничного строку, податковий кредит уже зменшено рядком 15. {}",
            labels(&late),
            authority.join(". ")
        ));
    }
    // For the returns within the term whose adjustment was not registered in time, line 15 stands.
    let expired: Vec<&InvoiceTerm> = closed.iter().copied().filter(|t| !t.late()).collect();
    if !expired.is_empty() {
        fix.push(format!(
            "Розрахунок коригування до {} уже не зареєструвати: податковий кредит уже зменшено рядком 15 (пп. «б» пп. 192.1.1 ПКУ)",
            labels(&expired)
        ));
    }
    if !open.is_empty() || without_invoice {
        let mut ask = format!("{ask} до решти ПН");
        for t in open.iter().filter(|t| t.short()) {
            ask.push_str(&format!("; {}", t.short_warning()));
        }
        fix.push(ask);
    }
    (cause, fix.join(". "))
}

/// The info diagnostic «the ratios hold», shown when no control has a finding.
fn ok_info(period: Period) -> Diagnostic {
    Diagnostic::from(Notice::new(
        VatNotice::ControlOk,
        format!(
            "ПДВ, {}: контрольні співвідношення виконуються",
            period.label_ua()
        ),
    ))
}

/// Closing step `vat.control`.
pub struct VatControlStep;

impl ClosingStep for VatControlStep {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "vat.control"
    }

    fn label(&self) -> &str {
        "Контроль ПДВ: перша подія, ПН/РК, сальдо 643"
    }

    fn order(&self) -> u32 {
        50
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let (mut diagnostics, active) = diagnostics(cx, org, period, cx.today())?;
        // Runs the controls that are rules of the registry: the coverage of the first event, the
        // registration in term, the special events, the type 14, the payment from the СЕА and the
        // balance of 643. Their codes are the codes of the rules.
        let rules = cx.check_rules(
            org,
            period,
            &RuleScope::rules(crate::control::rules::CLOSING_RULES),
            Gate::Close,
        )?;
        let active = active || !rules.is_empty();
        // What must be dated in the month blocks its closing.
        let blocking = crate::control::rules::special::BLOCK_AT_CLOSING;
        diagnostics.extend(rules.into_iter().map(|d| {
            if blocking.contains(&d.code()) {
                d.blocking()
            } else {
                d
            }
        }));
        if active && diagnostics.is_empty() {
            diagnostics.push(ok_info(period));
        }
        Ok(StepOutcome {
            movements: MovementSet::new(),
            diagnostics,
            skipped: !active,
        })
    }
}
