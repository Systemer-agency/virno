//! «Наказ про облікову політику» (`policy_order`): the print form of the report
//! `accounting_policy {org, date}`. It prints the edition of the accounting policy in force on the
//! date as the order that approves it.
//!
//! The engine builds the model of the order (requisites, sections, numbered clauses;
//! [`engine::report::policy_order::policy_order`]). This form adds the organization, the text
//! around the clauses and the signatures, and the template only lays them out.
//!
//! What the form follows:
//!
//! * Закон № 996-XIV ст. 8 ч. 5: the policy is determined «за погодженням з власником (власниками)
//!   або уповноваженим ним органом (посадовою особою) відповідно до установчих документів», so the
//!   form has the block «ПОГОДЖЕНО». This is the law's only requirement; it fixes no form of the
//!   order, and the mandatory details of a primary document (ст. 9) do not apply to an
//!   administrative document.
//! * Правила організації діловодства та архівного зберігання документів (наказ Мін'юсту від
//!   18.06.2015 № 1000/5, ред. від 04.04.2026; binding for enterprises of every form of ownership,
//!   розд. I п. 1), розд. II гл. 10 gives the parts of an order in sequence: п. 3 the heading that
//!   starts with «Про», п. 4 the preamble and the operative part, п. 5 «НАКАЗУЮ:» in capitals on a
//!   new line, п. 6 clauses in Arabic numerals, п. 9 the control, п. 10 the date the order applies
//!   from, stated in its text; гл. 1 п. 6: an order is changed only by a new order, so an edition
//!   that changes an approved one is «Про внесення змін до наказу від … № …»; гл. 1 п. 11: the
//!   requisites take ДСТУ 4163:2020 into account (the date, the place and the number on one line,
//!   the name under a signature; the text of the standard is not checked, unverified).
//! * Типова інструкція з діловодства (постанова КМУ від 17.01.2018 № 55, п. 87–93): a model for an
//!   enterprise outside the state sector.
//! * Методичні рекомендації № 635 (recommendations): п. 3.4, a change from a stated date.
//!
//! **The order approves the policy attached to it**, as the norms require. Правила № 1000/5
//! розд. II гл. 10 п. 6: «Розпорядча частина поділяється на пункти і підпункти, які нумеруються
//! арабськими цифрами. У кожному пункті повинні бути зазначені виконавці…, конкретні завдання
//! (доручення) і строки їх виконання»; п. 9: the control is the last clause; гл. 7 п. 1, 2, 5: a
//! document of a normative character (the accounting policy: principles, methods and procedures) is
//! approved by an administrative document with the stamp of approval; Типова інструкція № 55 п. 37:
//! the stamp «ЗАТВЕРДЖЕНО / Наказ … / від … № …» in the upper right corner of the first page;
//! п. 45: «що додається» in the text. So the form prints:
//!
//! 1. the order: the heading, the preamble (with the ground of a change, гл. 10 п. 4), «НАКАЗУЮ:»
//!    and three numbered clauses: «1. Затвердити Облікову політику підприємства, що додається, і
//!    застосовувати її з …» (for an order about a change: «Внести зміни до Облікової політики
//!    підприємства, затвердженої наказом від … № …, виклавши її в новій редакції, що додається,
//!    …»), «2. Головному бухгалтерові забезпечити …» (the executor, the task, the term), «3.
//!    Контроль за виконанням цього наказу залишаю за собою.»; then the signature of the head,
//!    «ПОГОДЖЕНО» and the acknowledgement;
//! 2. the attachment «ОБЛІКОВА ПОЛІТИКА» under the stamp «ЗАТВЕРДЖЕНО», with its sections and
//!    clauses under permanent numbers: the numbers of the operative part (1–3) and of the policy
//!    (1.1, 9.3, …) do not collide, as they would in one numbered text;
//! 3. after it, the reference appendices (the conditions the enterprise adopted elsewhere), each on
//!    its own page as «Додаток N (довідковий) до наказу».
//!
//! Skipped numbers are not reused; the norm allows this (Правила № 1000/5 require Arabic numerals,
//! not continuous numbering), and the policy says so under its title.
//!
//! An edition without its own order (no number and date, or those of the previous edition) is
//! printed as a draft, with the watermark «ПРОЄКТ» and blank lines for the number and date. Only a
//! norm checked against the primary source is printed in brackets after a clause. An unchecked one
//! is left out, since the head signs the order, but stays marked «перевірити» in the metadata and
//! the report (the interface keeps the mark).
//!
//! A section with no clause to print (all its options are settings of the program) is left out of
//! the order; its number stays assigned.
//!
//! An option without a value and without a default is left out of the order too: the head signs
//! what the enterprise decided, and «не встановлено» is not a decision. The report
//! `accounting_policy` still shows it, so the accountant sees what remains to be set. An option
//! whose missing value has a meaning for the program prints that meaning
//! (`NumberedOption::value_note("null", …)`).
//!
//! The operative clauses, the head's signature, «ПОГОДЖЕНО» and the acknowledgement stay on one
//! page. A signature may not be on a page without any text of the order, because a page with
//! signatures only could be attached to any text (the usual rule of record keeping; ДСТУ 4163:2020
//! is not checked, unverified; Типова інструкція № 55 п. 63: the agreement stamp goes «нижче
//! підпису на останній сторінці»).

use engine::prelude::*;
use engine::report::policy_order::{
    ACCOUNTING_POLICY, NOT_APPLICABLE, OrderClause, PolicyOrder, effective_text, order_ref,
    policy_order,
};

use serde::Serialize;

use crate::data;
use crate::format;

/// Code of the form.
pub const POLICY_ORDER: &str = "policy_order";
/// The watermark of an edition that no order approved.
pub const DRAFT_WATERMARK: &str = "ПРОЄКТ";
/// The heading of the first order.
pub const HEADING: &str = "Про облікову політику підприємства";

const TEMPLATE: &str = include_str!("../typ/policy_order.typ");

/// The preamble: the law the order is issued under (ч. 5 ст. 8 Закону № 996-XIV), the
/// standards and the recommendations it takes into account.
const PREAMBLE: &str = "Відповідно до частини п'ятої статті 8 Закону України від 16.07.1999 № 996-XIV «Про бухгалтерський облік та фінансову звітність в Україні», національних положень (стандартів) бухгалтерського обліку, з урахуванням Методичних рекомендацій щодо облікової політики підприємства, затверджених наказом Міністерства фінансів України від 27.06.2013 № 635, з метою забезпечення єдиних принципів, методів і процедур ведення бухгалтерського обліку, складання та подання фінансової звітності";

/// The caption of the block «ПОГОДЖЕНО».
const AGREEMENT_CAPTION: &str = "власник (власники) або уповноважений ним орган (посадова особа) — відповідно до установчих документів (ч. 5 ст. 8 Закону № 996-XIV)";

/// The norm printed in brackets after a clause, e.g. «КЗпП, ст. 108». The head signs the order, so
/// a norm not checked against the primary source is not printed at all: a wrong norm is worse than
/// none. It stays in the option metadata and in the report `accounting_policy` with «(перевірити)».
fn norm_note(clause: &OrderClause) -> Option<String> {
    clause
        .norm
        .as_ref()
        .filter(|_| clause.norm_verified)
        .cloned()
}

/// The heading of the order: the first one is «Про облікову політику підприємства», an order
/// that changes an approved edition names the order it changes.
pub fn heading(order: &PolicyOrder) -> String {
    match &order.previous {
        Some(p) => format!(
            "Про внесення змін до наказу від {} № {} «{HEADING}»",
            format::date(p.date),
            p.number
        ),
        None => HEADING.to_string(),
    }
}

/// Clause 1 of the operative part: what the order does with the policy attached to it and from
/// which date (Правила № 1000/5 розд. II гл. 10 п. 6, 10; гл. 7 п. 1, 2; Типова інструкція № 55
/// п. 45 — «що додається»).
pub fn opening(order: &PolicyOrder) -> String {
    let from = effective_text(order);
    match &order.previous {
        Some(p) => format!(
            "Внести зміни до Облікової політики підприємства, затвердженої {}, виклавши її в новій редакції, що додається, і застосовувати її {from}.",
            order_ref(&p.number, p.date).replacen("наказ ", "наказом ", 1)
        ),
        None => format!(
            "Затвердити Облікову політику підприємства, що додається, і застосовувати її {from}."
        ),
    }
}

/// Clause 2: the executor, the task and the term (Правила № 1000/5 розд. II гл. 10 п. 6). The
/// executor is named by position; that person signs the acknowledgement below.
pub const EXECUTION: &str = "Головному бухгалтерові забезпечити ведення бухгалтерського обліку, складання і подання фінансової звітності відповідно до Облікової політики підприємства — постійно.";

/// Clause 3, the last one: the control (Правила № 1000/5 розд. II гл. 10 п. 9).
pub const CONTROL: &str = "Контроль за виконанням цього наказу залишаю за собою.";

/// The title of the attachment the order approves.
pub const POLICY_TITLE: &str = "ОБЛІКОВА ПОЛІТИКА";

/// The note under the title of the policy: the numbers are permanent and skipped ones are not
/// reused (Правила № 1000/5 розд. II гл. 9 п. 6, гл. 10 п. 6 — Arabic numerals, not a
/// continuous numbering).
pub const NUMBERING_NOTE: &str = "Номери розділів і пунктів облікової політики сталі й не змінюються в наступних редакціях; пропущені номери не використовуються.";

/// The data of `policy_order.typ`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OrderData<'a> {
    frame: data::Frame,
    org: OrgLine<'a>,
    date: Option<String>,
    number: &'a str,
    place: &'a str,
    title: String,
    preamble: &'static str,
    opening: String,
    points: [Point; 3],
    policy: PolicyStamp,
    sections: Vec<Section>,
    appendices: Vec<Section>,
    appendix_of: Option<String>,
    appendix_note: Option<String>,
    change: bool,
    change_ground: &'a str,
    control: &'static str,
    head: Signer,
    agreement: Agreement,
    accountant: Signer,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OrgLine<'a> {
    name: &'a str,
    code: &'a str,
    code_label: &'a str,
}

#[derive(Serialize)]
struct Point {
    number: &'static str,
    text: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PolicyStamp {
    title: &'static str,
    edition: String,
    note: &'static str,
    approved_by: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Section {
    no: String,
    title: String,
    not_applicable: &'static str,
    note: String,
    clauses: Vec<Clause>,
    /// The label of an appendix: «Додаток», «Додаток 1».
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
}

#[derive(Serialize)]
struct Clause {
    number: String,
    text: String,
    norm: Option<String>,
}

#[derive(Serialize)]
struct Signer {
    position: &'static str,
    name: kernel::SignatoryName,
}

#[derive(Serialize)]
struct Agreement {
    caption: &'static str,
}

/// «Наказ про облікову політику»: the organization, «НАКАЗ» with its date, place and number, the
/// heading, the preamble, the sections with their numbered clauses, the closing provisions, the
/// signature of the head, the agreement with the owner and the chief accountant's acknowledgement.
pub struct PolicyOrderForm;

impl PrintForm for PolicyOrderForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(POLICY_ORDER, "Наказ про облікову політику")
            .report(ACCOUNTING_POLICY)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Report { params, .. } = input else {
            return Err(Error::internal(format!(
                "друкована форма «{POLICY_ORDER}» друкує лише звіти"
            )));
        };
        // saturate: params that are not an object read as an empty object, and the required fields are then reported as missing
        let obj = params.as_object().cloned().unwrap_or_default();
        let org = obj.req_id("org", "Організація")?;
        let date = obj.req_date("date", "На дату")?;
        let party = ctx.organization(&org, date)?;
        if data::is_entrepreneur(&party) {
            return Err(Error::business(
                "Наказ про облікову політику складає юридична особа: фізична особа — підприємець облікової політики не визначає (Закон № 996-XIV, ст. 2)",
            ));
        }
        let order = policy_order(ctx, &org, date)?;
        if order.valid_from.is_none() {
            return Err(Error::business(format!(
                "На {} облікова політика організації ще не діяла: оберіть дату, не ранішу за початок її першої редакції",
                format::date(date)
            )));
        }
        let approved = order.approved();
        let edition = format!("редакція {}", effective_text(&order));
        let mut frame = data::Frame::report("Наказ про облікову політику", &edition, false);
        if !approved {
            frame.watermark = Some(DRAFT_WATERMARK.to_string());
        }
        let section_of = |s: &'_ engine::report::policy_order::OrderSection| Section {
            // The block of tax decisions has no section number; its clauses keep their permanent
            // numbers.
            no: if s.tax_decisions {
                String::new()
            } else {
                s.no.to_string()
            },
            title: s.title.clone(),
            not_applicable: if s.applies { "" } else { NOT_APPLICABLE },
            note: s.note.clone(),
            clauses: s
                .clauses
                .iter()
                .filter(|c| !c.is_unset())
                .map(|c| Clause {
                    number: c.number.clone(),
                    text: c.sentence(),
                    norm: norm_note(c),
                })
                .collect(),
            label: None,
        };
        // A section that applies but has no clause to print is left out: its options are settings
        // of the program, not elements of the policy (its number stays assigned).
        let sections: Vec<Section> = order
            .sections
            .iter()
            .filter(|s| !s.appendix && (!s.applies || s.clauses.iter().any(|c| !c.is_unset())))
            .map(section_of)
            .collect();
        // A reference appendix is printed when it applies and has something to say; several are
        // numbered «Додаток 1», «Додаток 2» in the order of their sections.
        let mut appendices: Vec<Section> = order
            .sections
            .iter()
            .filter(|s| s.appendix && s.applies && s.clauses.iter().any(|c| !c.is_unset()))
            .map(section_of)
            .collect();
        let several = appendices.len() > 1;
        for (i, a) in appendices.iter_mut().enumerate() {
            a.label = Some(if several {
                format!("Додаток {}", i + 1)
            } else {
                "Додаток".to_string()
            });
        }
        let appendix_note = match appendices.as_slice() {
            [] => None,
            [one] => Some(format!(
                "{}: довідковий додаток до цього наказу.",
                one.title
            )),
            many => Some(format!(
                "Довідкові додатки до цього наказу: {}.",
                many.iter()
                    .enumerate()
                    .map(|(i, a)| format!("{} — {}", i + 1, a.title))
                    .collect::<Vec<_>>()
                    .join("; ")
            )),
        };
        // «Додаток до наказу від 02.01.2026 № 1-ОП»; a draft leaves the date and the number blank
        let appendix_of = match order.order_date {
            Some(d) if approved => Some(format!(
                "до наказу від {} № {}",
                format::date(d),
                order.number
            )),
            _ => None,
        };
        // The ground of a change (НП(С)БО 6 п. 9) is printed in an order that changes an approved
        // edition (with a blank line to fill in if empty) and whenever the accountant entered it;
        // `policy.set` asks for it when an already applied policy changes.
        let change = order.is_change() || !order.change_ground.is_empty();
        let date = if approved {
            order.order_date.map(format::date)
        } else {
            None
        };
        let number = if approved { order.number.as_str() } else { "" };
        let opening = opening(&order);
        let data = OrderData {
            frame,
            org: OrgLine {
                name: &party.full_name,
                code: &party.code,
                code_label: party.code_label.label(),
            },
            date,
            number,
            place: &order.place,
            title: heading(&order),
            preamble: PREAMBLE,
            opening: opening.clone(),
            // The operative part: numbered clauses (Правила № 1000/5 розд. II гл. 10 п. 6, 9).
            points: [
                Point {
                    number: "1",
                    text: opening,
                },
                Point {
                    number: "2",
                    text: EXECUTION.to_string(),
                },
                Point {
                    number: "3",
                    text: CONTROL.to_string(),
                },
            ],
            // The attachment approved by the order: the stamp (Типова інструкція № 55 п. 37).
            policy: PolicyStamp {
                title: POLICY_TITLE,
                edition: edition.clone(),
                note: NUMBERING_NOTE,
                // «Наказ» without the enterprise name: the name would have to be in the genitive
                // («Наказ Товариства…»), which the program cannot decline; the name is printed on
                // the line under the policy title
                approved_by: "Наказ",
            },
            sections,
            appendices,
            appendix_of,
            appendix_note,
            change,
            change_ground: &order.change_ground,
            control: CONTROL,
            head: Signer {
                position: data::head_position(&party),
                name: party.director_name.clone(),
            },
            agreement: Agreement {
                caption: AGREEMENT_CAPTION,
            },
            accountant: Signer {
                position: "Головний бухгалтер",
                name: party.accountant_name.clone(),
            },
        };
        data::source(
            TEMPLATE,
            &data,
            format!("Наказ про облікову політику, {edition}"),
        )
    }
}
