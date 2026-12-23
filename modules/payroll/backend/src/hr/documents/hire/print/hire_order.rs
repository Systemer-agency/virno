//! HR orders on the standard forms of the Держкомстат України order of 05.12.2008 № 489:
//!
//! * `hr.hire_order` — «Наказ (розпорядження) про прийняття на роботу» (типова форма № П-1),
//!   document `hr.hire`;
//! * `hr.vacation_order` — «Наказ (розпорядження) про надання відпустки» (типова форма № П-3),
//!   document `hr.vacation`, with the calculation of the vacation pay on the back side: the
//!   earnings and days of the 12 months of the base period by month, the average daily earnings
//!   (Порядок обчислення середньої заробітної плати, постанова КМУ від 08.02.1995 № 100), the
//!   accrual by months of the vacation, PDFO, military levy and the amount to pay;
//! * `hr.dismissal_order` — «Наказ (розпорядження) про припинення трудового договору (контракту)»
//!   (типова форма № П-4), document `hr.dismissal`, with the calculation of the compensation for
//!   unused vacation (ст. 83 КЗпП, ст. 24 Закону «Про відпустки»).
//!
//! Mandatory details (Art. 9 of Law 996-XIV): the form name, the number and date of the order, the
//! organization with its ЄДРПОУ code, the employee with the personnel number, the content of the
//! order, the position and name of the head with a place to sign, the employee's acknowledgement;
//! for the calculations, the positions and names of the accountants.

use crate::hr::print::common::data_value;
use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::TypedRow;
use print::{data, format};
use serde::Serialize;

use crate::hr::documents::common::TermsFields;
use crate::hr::documents::hire::HireHeader;
use crate::hr::model::catalogs::employee::ContractKind;
use crate::hr::model::work_rate::WorkRate;
use crate::hr::queries::employment::doc_types;
use crate::print::common::{
    date_quoted, employee_of, expect_document, form_ref_489, head_signature, hryvnias, org_block,
    person, rate_text, source,
};

pub const HIRE_ORDER: &str = "hr.hire_order";
const HIRE_TYP: &str = include_str!("../../../../../templates/hire_order.typ");
/// «повна зайнятість» / «неповна зайнятість (0,5 ставки)».
fn employment_text(rate: WorkRate) -> String {
    if rate.is_full() {
        "повна зайнятість".to_string()
    } else {
        format!("неповна зайнятість ({} ставки)", rate_text(rate.value()))
    }
}

/// «Умови прийняття на роботу» of П-1: the place of work (main, combination), the kind of the
/// employment contract with its term and the absent employee replaced (ст. 23 КЗпП).
fn hire_conditions(
    employment: crate::hr::model::catalogs::employee::EmploymentType,
    contract_kind: Option<ContractKind>,
    contract_end: Option<NaiveDate>,
    replaces: &str,
) -> String {
    use crate::hr::model::catalogs::employee::EmploymentType;
    let mut parts: Vec<String> = Vec::new();
    parts.push(
        match employment {
            EmploymentType::InternalCombo => "за внутрішнім сумісництвом",
            EmploymentType::ExternalCombo => "за зовнішнім сумісництвом",
            // A contractor has no hire order: the main place of work.
            EmploymentType::Main | EmploymentType::Gph | EmploymentType::Gig => {
                "за основним місцем роботи"
            }
        }
        .to_string(),
    );
    let till = contract_end
        .map(|d| format!(" до {}", format::date(d)))
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        .unwrap_or_default();
    parts.push(match contract_kind {
        Some(ContractKind::Fixed) => format!("строковий трудовий договір{till}"),
        Some(ContractKind::Seasonal) => format!("сезонна робота{till}"),
        Some(ContractKind::Contract) => format!("за умовами контракту{till}"),
        Some(ContractKind::NonfixedHours) => {
            "трудовий договір з нефіксованим робочим часом (ст. 21¹ КЗпП)".to_string()
        }
        Some(ContractKind::Indefinite) | None => "безстроковий трудовий договір".to_string(),
    });
    if !replaces.trim().is_empty() {
        parts.push(format!(
            "на час відсутності основного працівника ({})",
            replaces.split_whitespace().collect::<Vec<_>>().join(" ")
        ));
    }
    parts.join(", ")
}

/// «Прийняття на роботу» — типова форма № П-1.
pub struct HireOrder;

/// The data of the template `hire_order.typ`.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct HireOrderData {
    frame: Value,
    form_ref: Value,
    org: Value,
    number: String,
    date: String,
    employee: Value,
    rnokpp: String,
    start_date: String,
    end_date: String,
    conditions: String,
    employment: String,
    schedule: String,
    division: String,
    probation: String,
    salary: String,
    basis: String,
    head: Value,
}

impl PrintForm for HireOrder {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(HIRE_ORDER, "Наказ про прийняття на роботу (П-1)")
            .document(doc_types::HIRE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, "Наказ про прийняття на роботу")?;
        let title = "Наказ про прийняття на роботу";
        let org = ctx.organization(&doc.org, doc.date)?;
        let emp = employee_of(ctx, doc)?;
        // A draft prints too: the fields are read one by one, only the start date is required.
        let (f, t) = (HireHeader::F, TermsFields::F);
        let start = doc.header.read_req(f.start_date)?;
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        let rate = doc.header.read(t.work_rate)?.unwrap_or(WorkRate::FULL);
        // The order's terms; whatever the order leaves blank comes from the card (its first
        // version).
        let card = crate::hr::queries::employment::Terms::of_card(&emp);
        let terms = crate::hr::queries::employment::Terms {
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            salary: doc.header.read(t.salary)?.unwrap_or_default(),
            rate: WorkRate::new(rate.value()),
            position: doc
                .header
                .read(t.position)?
                .map(|r| r.id())
                .or(card.position),
            division: doc
                .header
                .read(t.division)?
                .map(|r| r.id())
                .or(card.division),
            schedule: doc
                .header
                .read(f.work_schedule)?
                .map(|r| r.id())
                .or(card.schedule),
            expense_account: None,
            ..card
        };
        let contract_kind = doc.header.read(f.contract_kind)?;
        let contract_end = doc.header.read(f.contract_end)?;
        let replaces = match doc.header.read(f.replaces_employee)? {
            Some(r) => ctx
                .catalog_item_opt(&r.id())?
                .map(|i| i.name)
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                .unwrap_or_default(),
            None => String::new(),
        };
        let probation = match (
            doc.header.read(f.probation_months)?.filter(|m| *m > 0),
            doc.header.read(f.probation_end)?,
        ) {
            (Some(m), end) => {
                let months = format!(
                    "{m} {}",
                    print::words::plural(m.unsigned_abs(), ["місяць", "місяці", "місяців"])
                );
                match end {
                    Some(e) => format!("{months}, до {}", format::date(e)),
                    None => months,
                }
            }
            (None, _) => "без випробування".to_string(),
        };
        let data = data_value(&HireOrderData {
            frame: data::document_frame(ctx, doc, title),
            form_ref: form_ref_489("П-1"),
            org: org_block(&org),
            number: doc.number.clone(),
            date: format::date(doc.date),
            employee: person(ctx, &emp, &terms)?,
            rnokpp: emp.rnokpp.clone(),
            start_date: date_quoted(start),
            end_date: contract_end
                .filter(|_| contract_kind.is_some_and(ContractKind::has_end))
                .map(date_quoted)
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                .unwrap_or_default(),
            conditions: hire_conditions(emp.employment, contract_kind, contract_end, &replaces),
            employment: employment_text(rate),
            schedule: crate::hr::print::common::schedule_name(
                ctx,
                &doc.org,
                terms.schedule.map(engine::typed::Ref::new),
            )?,
            division: crate::hr::print::common::item_name(ctx, terms.division)?,
            probation,
            salary: hryvnias(terms.salary),
            basis: (doc.comment.trim()).to_string(),
            head: head_signature(&org),
        });
        Ok(source(HIRE_TYP, data, data::document_file_name(title, doc)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use rust_decimal_macros::dec;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn conditions_of_hire() {
        use crate::hr::model::catalogs::employee::EmploymentType;
        assert_eq!(
            hire_conditions(
                EmploymentType::Main,
                Some(ContractKind::Indefinite),
                None,
                ""
            ),
            "за основним місцем роботи, безстроковий трудовий договір"
        );
        assert_eq!(
            hire_conditions(
                EmploymentType::ExternalCombo,
                Some(ContractKind::Fixed),
                Some(d("2027-06-30")),
                "Коваль Олена Іванівна"
            ),
            "за зовнішнім сумісництвом, строковий трудовий договір до 30.06.2027, на час відсутності основного працівника (Коваль Олена Іванівна)"
        );
    }

    #[test]
    fn employment_by_rate() {
        assert_eq!(employment_text(WorkRate::FULL), "повна зайнятість");
        assert_eq!(
            employment_text(WorkRate::new(dec!(0.5))),
            "неповна зайнятість (0,5 ставки)"
        );
    }
}
