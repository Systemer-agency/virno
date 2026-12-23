//! `hr.military_list_print`: «Списки персонального військового обліку» (додаток 5 Порядку № 1487),
//! landscape, for the report `hr.military_list`.
//!
//! The appendix is published as a file on zakon.rada.gov.ua.

use chrono::NaiveDate;
use engine::prelude::*;
use print::data::{self, Align, Col, Table};
use print::format;
use serde::Serialize;

use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::policy::HrPolicy;
use crate::hr::print::common::{data_value, position_on};
use crate::hr::reports::common::{OnDateParams, read_params};
use crate::print::common::{date_quoted, head_signature, org_block, source};

pub const MILITARY_LIST_PRINT: &str = "hr.military_list_print";

const MILITARY_LIST_TEMPLATE: &str = include_str!("../../../../../templates/military_list.typ");

/// A list of a group of п. 36 in the data of `military_list.typ`.
#[derive(Serialize, Debug, Clone, PartialEq)]
struct GroupData {
    title: String,
    rows: Value,
    count: String,
}

/// The data of the template `military_list.typ`.
#[derive(Serialize, Debug, Clone, PartialEq)]
struct MilitaryListData {
    frame: Value,
    org: Value,
    date: String,
    subtitle: &'static str,
    groups: Vec<GroupData>,
    count: String,
    note: &'static str,
    head: Value,
    signatures: Vec<Value>,
}

/// The person responsible for the military registration (policy `hr.militaryOfficer`), else
/// blank lines to fill in.
fn military_officer(ctx: &ReadCtx<'_>, org: &Id, date: NaiveDate, role: &str) -> Result<Value> {
    let policy = HrPolicy::for_org(ctx, org, date)?;
    let officer = policy
        .military_officer
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        .and_then(|r| Employee::load(ctx, &r.id()).ok());
    Ok(match officer {
        Some(emp) => data::signature(
            role,
            &position_on(ctx, org, &emp, date)?,
            &engine::kernel::SignatoryName::of(&emp.name),
        ),
        None => data::signature(role, "", &engine::kernel::SignatoryName::BLANK),
    })
}

/// «Списки персонального військового обліку» (додаток 5 Порядку № 1487), from the report.
pub struct MilitaryListPrint;

impl PrintForm for MilitaryListPrint {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            MILITARY_LIST_PRINT,
            "Списки персонального військового обліку (додаток 5)",
        )
        .report("hr.military_list")
        .default_form()
        .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Report { params, result, .. } = input else {
            return Err(Error::internal(
                "Списки персонального військового обліку друкуються зі звіту «Список персонального військового обліку»",
            ));
        };
        let p: OnDateParams = read_params(params)?;
        let (org_id, date) = (p.org.id(), p.date);
        let org = ctx.organization(&org_id, date)?;
        // 18 columns of додаток 5 (ред. № 916 зі змінами № 812; the set of columns and their order
        // are checked). The headers are those of the form word for word: a form of the Cabinet of
        // Ministers is printed as it is established, and its text has been read.
        // not-a-norm: form: the 18 columns of annex 5 to Порядок № 1487 and their width weights are
        // the structure of the approved form and its layout
        const COLS: &[(&str, &str, u32)] = &[
            ("n", "Порядковий номер", 0),
            ("category", "Категорія військового обов'язку", 2),
            ("rank", "Військове звання", 2),
            (
                "name",
                "Прізвище, власне ім'я та по батькові (за наявності)",
                3,
            ),
            ("birthDate", "Число, місяць, рік народження", 0),
            (
                "registryNumber",
                "Реєстраційний номер облікового запису в Єдиному державному реєстрі призовників, військовозобов'язаних та резервістів",
                2,
            ),
            (
                "rnokpp",
                "Реєстраційний номер облікової картки платника податків (за наявності)",
                0,
            ),
            ("vos", "Військово-облікова спеціальність", 1),
            (
                "vod",
                "Реквізити військово-облікового документа (серія (за наявності), номер, ким та коли видано, час та дата формування)",
                2,
            ),
            (
                "passport",
                "Реквізити паспорта громадянина України (серія (за наявності), номер, ким та коли видано)",
                2,
            ),
            (
                "address",
                "Адреса задекларованого/зареєстрованого або фактичного місця проживання",
                3,
            ),
            (
                "tck",
                "Найменування територіального центру комплектування та соціальної підтримки, органу СБУ, відповідного підрозділу розвідувального органу, в якому перебуває на військовому обліку",
                2,
            ),
            (
                "deferral",
                "Відомості про наявність відстрочки від призову на військову службу (направлення для проходження базової військової служби)",
                2,
            ),
            (
                "specialRecord",
                "Відомості про перебування на спеціальному військовому обліку",
                1,
            ),
            (
                "serviceInfo",
                "Відомості про проходження військової служби",
                2,
            ),
            (
                "mobilization",
                "Відомості про наявність мобілізаційного розпорядження (дата видачі)",
                1,
            ),
            (
                "position",
                "Посада, реквізити акта про призначення на посаду/ звільнення з посади",
                3,
            ),
            (
                "notice",
                "Реквізити повідомлення про призначення на посаду/ звільнення з посади",
                2,
            ),
        ];
        let table = || {
            Table::new(
                COLS.iter()
                    .map(|(key, label, w)| match (*key, *w) {
                        ("n", _) => Col::fixed(label, 10, Align::Center),
                        ("rnokpp", _) => Col::fixed(label, 20, Align::Center),
                        (_, 0) => Col::fixed(label, 16, Align::Center),
                        (_, w) => Col::text(label, w),
                    })
                    .collect(),
            )
            .size(60)
            .numbers()
        };
        // A separate list for every group of п. 36 (the report rows are sorted by group).
        let group_of = |r: &ReportRow| {
            r.cells
                .get("group")
                .and_then(Value::as_str)
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                .unwrap_or_default()
                .to_string()
        };
        let mut groups: Vec<(String, Table, usize)> = Vec::new();
        for rows in result.rows.chunk_by(|a, b| group_of(a) == group_of(b)) {
            // `chunk_by` yields no empty slice
            let [first, ..] = rows else { continue };
            let mut t = table();
            for r in rows {
                t.row(
                    COLS.iter()
                        .map(|(k, _, _)| match r.cells.get(*k) {
                            Some(Value::String(s)) if *k == "birthDate" => kernel::parse_date(s)
                                .map(format::date)
                                .unwrap_or_else(|_| s.clone()),
                            Some(Value::String(s)) => s.clone(),
                            Some(Value::Null) | None => String::new(),
                            Some(v) => v.to_string(),
                        })
                        .collect(),
                );
            }
            groups.push((group_of(first), t, rows.len()));
        }
        let groups: Vec<GroupData> = groups
            .into_iter()
            .enumerate()
            .map(|(i, (title, mut t, count))| {
                t.fit_width(data::LANDSCAPE_WIDTH_MM);
                GroupData {
                    title: format!("{}. {title}", i + 1),
                    rows: t.to_json(),
                    count: count.to_string(),
                }
            })
            .collect();
        let title = "Списки персонального військового обліку";
        let data = MilitaryListData {
            frame: data::report_frame(title, &format!("на {}", format::date(date)), true),
            org: org_block(&org),
            date: date_quoted(date),
            subtitle: "Додаток 5 до Порядку організації та ведення військового обліку призовників, військовозобов'язаних та резервістів (постанова КМУ від 30.12.2022 № 1487)",
            groups,
            count: result.rows.len().to_string(),
            note: "Списки складаються окремо за групами (п. 36): у кожній групі спершу особи, які мають мобілізаційні розпорядження, далі заброньовані (п. 43). Щороку станом на 1 січня до 25 січня списки підписують керівник і особа, відповідальна за ведення військового обліку, і реєструють у службі діловодства підприємства (п. 40 Порядку № 1487); зміни вносяться у п'ятиденний строк (п. 34, 41, 42).",
            head: head_signature(&org),
            signatures: vec![military_officer(
                ctx,
                &org_id,
                date,
                "Відповідальний за ведення військового обліку",
            )?],
        };
        Ok(source(
            MILITARY_LIST_TEMPLATE,
            data_value(&data),
            format!("{title} на {}", format::date(date)),
        ))
    }
}
