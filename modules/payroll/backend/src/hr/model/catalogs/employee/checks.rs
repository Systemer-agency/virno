//! Errors and warnings of the employee card (its checks), split out of [`super`] to keep the file
//! within the layout limit.

use super::*;

use crate::hr::rules::notices::HrCardNotice as C;

/// Payroll rules of an employee card (run after the core's identity rules): errors of the
/// [`EmployeeTerms`] extension on its own fields and on those it guards, namely the РНОКПП of the
/// core card and «Основне місце роботи» of [`EmployeeJob`]. The messages come in the order of the
/// rules.
pub(crate) fn employee_errors(
    ctx: &dyn PostingReads,
    item: &CatalogItem,
    out: &mut Checks<EmployeeTerms>,
) -> Result<()> {
    if item.is_group {
        return Ok(());
    }
    let (core, job, terms) = (EmployeeData::F, EmployeeJob::F, EmployeeTerms::F);
    let text =
        |r: &Row, f: engine::typed::FieldId<String>| -> Result<String> { r.read_or_default(f) };
    // A blank or unknown kind is reported by the field's own check (saving fills a blank one).
    let Some(employment) =
        EmploymentType::parse(&text(&item.data, EmploymentText::F.employment_type.any())?)
    else {
        return Ok(());
    };
    let rnokpp = text(&item.data, core.rnokpp.any())?;
    if employment == EmploymentType::Main && engine::people::employee::rnokpp_is_valid(&rnokpp) {
        // Only one main place of work per person in an organization (the same person may have
        // combined jobs and civil-law contracts here).
        let dup = ctx
            .catalog_list(&engine::CatalogFilter {
                catalog_type: EMPLOYEE.into(),
                org: item.org,
                ids_not: [item.id].into_iter().collect(),
                data_in: [
                    (
                        EmployeeData::K.rnokpp.name().to_string(),
                        vec![json!(rnokpp)],
                    ),
                    (
                        EmployeeJob::K.employment_type.name().to_string(),
                        vec![json!(EmploymentType::Main.code())],
                    ),
                ]
                .into_iter()
                .collect(),
                data_defaults: [(
                    job.employment_type.name().to_string(),
                    json!(EmploymentType::Main.code()),
                )]
                .into_iter()
                .collect(),
                ..Default::default()
            })?
            .0
            .into_iter()
            .next()
            .map(|i| i.name);
        if let Some(name) = dup {
            out.error_on(
                core.rnokpp,
                format!(
                    "Працівник з РНОКПП {rnokpp} уже має основне місце роботи в організації: «{name}». Для сумісництва оберіть відповідний вид зайнятості"
                ),
            );
        }
    }
    // The PSP applies at one place that the payer chooses by application (ПКУ пп. 169.2.1,
    // 169.2.2): the main place or an external part-time job. An internal part-time job is with the
    // same employer, whose benefit goes through the main record (п. 169.1), and a civil-law or gig
    // fee is not a wage (абз. 2 пп. 169.2.3).
    if item.data.read(terms.psp)?.is_some_and(|b| b) {
        let refusal = match employment {
            EmploymentType::Main | EmploymentType::ExternalCombo => None,
            EmploymentType::InternalCombo => Some(
                "Податкову соціальну пільгу від одного роботодавця застосовують за одним місцем (п. 169.1, пп. 169.2.1 ПКУ): заяву про застосування пільги подають на записі основного місця роботи в цій організації",
            ),
            EmploymentType::Gph | EmploymentType::Gig => Some(
                "Податкова соціальна пільга не застосовується до доходів, інших ніж заробітна плата (абз. 2 пп. 169.2.3 ПКУ)",
            ),
        };
        if let Some(text) = refusal {
            out.error(terms.psp, text);
        }
    }
    if employment == EmploymentType::InternalCombo {
        match item.data.read(job.main_record)? {
            None => {
                out.error_on(
                    MAIN_RECORD,
                    "Для внутрішнього сумісництва вкажіть запис основного місця роботи",
                );
            }
            Some(main) => match ctx.catalog_item_opt(&main.id())? {
                Some(m)
                    if m.catalog_type == EMPLOYEE
                        && m.org == item.org
                        && EmploymentType::parse(&text(
                            &m.data,
                            EmploymentText::F.employment_type.any(),
                        )?) == Some(EmploymentType::Main) =>
                {
                    if !rnokpp.is_empty() && text(&m.data, core.rnokpp.any())? != rnokpp {
                        out.error_on(
                            MAIN_RECORD,
                            format!(
                                "Основне місце роботи «{}» належить іншій особі (інший РНОКПП)",
                                m.name
                            ),
                        );
                    }
                }
                _ => {
                    out.error_on(
                        MAIN_RECORD,
                        "Оберіть запис основного місця роботи цієї організації",
                    );
                }
            },
        }
    }
    if let Some(n) = item.data.read(terms.psp_children)?
        && n < 0
    {
        out.error(terms.psp_children, "Кількість дітей не може бути від'ємною");
    }
    // The platform checks the IBAN by the single IBAN policy of every field with the IBAN semantic
    // (`kernel::requisites::check_iban`).
    if let Some(s) = item.data.read(terms.salary)?
        && s.is_negative()
    {
        out.error(terms.salary, "Оклад не може бути від'ємним");
    }
    let max_rate = WORK_RATE_MAX.get_in_check(ctx)?;
    if let Some(rate) = item.data.read(terms.work_rate)?
        && !rate.in_range(max_rate)
    {
        out.error(
            terms.work_rate,
            format!(
                "Ставка має бути більшою за 0 і не більшою за {}",
                WorkRate::max_text(max_rate)
            ),
        );
    }
    Ok(())
}

/// The card's «Дата прийняття» stands for an employee taken over: one hired before accounting
/// started, with no order in the program. A date on or after the start of accounting with no posted
/// hire order hires the person by the card alone. Then there is no hire notice to the ДПС
/// (J3001005, постанова КМУ від 17.06.2015 № 413: before the employee is admitted to work), no
/// order in the personnel history and no document in Д5 (графа 16). In the program a hire comes
/// from the order «Прийняття на роботу», and the card says so instead of rejecting the date.
pub(crate) fn employee_warnings(
    ctx: &dyn engine::BoundedReads,
    item: &CatalogItem,
) -> Result<Vec<engine::notice::Notice>> {
    if item.is_group {
        return Ok(Vec::new());
    }
    let mut out = vacation_rights_warnings(ctx, item)?;
    out.extend(hire_warnings(ctx, item)?);
    out.extend(account_warning(ctx, item)?);
    Ok(out)
}

/// The «Типовий рахунок витрат» set in the division explicitly, when it is an account of the wages.
pub(super) fn explicit_account(division: &CatalogItem) -> Result<Option<String>> {
    Ok(division
        .data_draft::<engine::core_catalogs::DivisionData>()
        .strict()?
        .default_cost_account
        .map(|a| a.code().trim().to_string())
        .filter(|a| EXPENSE_ACCOUNTS.iter().any(|e| a.starts_with(e))))
}

/// The card's division (`None` if there is none or it is not found; a malformed value is the
/// field's error).
pub(super) fn division_of(
    ctx: &dyn engine::BoundedReads,
    item: &CatalogItem,
) -> Result<Option<CatalogItem>> {
    match item.data.read(EmployeeData::F.division)? {
        Some(d) => ctx.catalog_item_opt(&d.id()),
        None => Ok(None),
    }
}

/// Warns when the card's wage account differs from that of its division (for example, a main
/// production worker on 92 «Адміністративні витрати»). It is a warning, not a rejection, because
/// the accountant may charge the wages elsewhere on purpose (НП(С)БО 16 п. 11, 18).
fn account_warning(
    ctx: &dyn engine::BoundedReads,
    item: &CatalogItem,
) -> Result<Vec<engine::notice::Notice>> {
    let Some(division) = division_of(ctx, item)? else {
        return Ok(Vec::new());
    };
    let Some(address) = item.data.read(EmployeeTerms::F.expense)? else {
        return Ok(Vec::new());
    };
    let account = address.account.code().trim().to_string();
    let Some(expected) = explicit_account(&division)? else {
        return Ok(Vec::new());
    };
    if account.is_empty() || account.starts_with(&expected) || expected.starts_with(&account) {
        return Ok(Vec::new());
    }
    Ok(vec![engine::notice::Notice::on(
        C::EmployeeAccountNotDivision,
        FieldError::new(
            format!(
                "data.{}.{}",
                EmployeeTerms::F.expense.name(),
                engine::meta::ADDRESS_ACCOUNT
            ),
            format!(
                "Рахунок витрат {account} не відповідає підрозділу «{}» (типовий рахунок витрат підрозділу — {expected}): перевірте, куди відносити зарплату працівника",
                division.name
            ),
        ),
    )])
}

/// The warning for a card hired by its date alone (see above).
fn hire_warnings(
    ctx: &dyn engine::BoundedReads,
    item: &CatalogItem,
) -> Result<Vec<engine::notice::Notice>> {
    let Some(hire) = item.data.read(EmployeeData::F.hire_date)? else {
        return Ok(Vec::new());
    };
    let from_data = item.data.read(DataOrg::F.org)?.map(|r| r.id());
    let Some(org) = item.org.or(from_data) else {
        return Ok(Vec::new());
    };
    let emp = Employee::from_item(item)?;
    if emp.employment.is_contractor() {
        return Ok(Vec::new());
    }
    let Some(start) = engine::closing::accounting_start(ctx, &org)? else {
        return Ok(Vec::new());
    };
    if hire < start {
        return Ok(Vec::new());
    }
    let records = ctx.info_history(
        crate::hr::registers::payroll_hr::HR_REGISTER,
        Some(&org),
        &[&item.id.to_string()],
    )?;
    if !crate::hr::queries::employment::card_hire_applies(
        &emp,
        &records.iter().collect::<Vec<_>>(),
    )? {
        return Ok(Vec::new());
    }
    let d = crate::domain::text::fmt_date(hire);
    Ok(vec![engine::notice::Notice::on(
        C::EmployeeHiredByCardOnly,
        FieldError::new(
            format!("data.{}", EmployeeData::F.hire_date.name()),
            format!(
                "«Дата прийняття» {d} — не раніше за початок обліку в програмі ({}), а наказу про прийняття немає: працівника прийнято лише карткою — без повідомлення ДПС про прийняття (J3001005), без наказу в кадровій історії й номера документа в Д5 (графа 16). Оформіть «Прийняття на роботу» з датою початку роботи {d}: прийняття тоді йде з наказу, дату в картці можна лишити. Дату в картці без наказу заповнюють лише для працівників, прийнятих до початку обліку",
                crate::domain::text::fmt_date(start)
            ),
        ),
    )])
}
