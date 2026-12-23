//! `hr.tck_notice_print` — «Повідомлення про зміну облікових даних» (додаток 4 Порядку № 1487),
//! document `hr.tck_notice`.
//!
//! The appendix is published as a file on zakon.rada.gov.ua; its columns are taken from secondary
//! sources, so the layout carries «(перевірити)» in its subtitle.

use crate::hr::print::common::data_value;
use engine::prelude::*;
use engine::typed::TypedRow;
use print::{data, format};
use serde::Serialize;

use crate::hr::documents::tck_notice::{
    NoticeSource, T_ROWS as NOTICE_ROWS, TCK_NOTICE, TckEvent, TckNoticeHeader, TckNoticeRow,
    change_row,
};
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::catalogs::person::{
    MilitaryRowDraft, PersonHrDraft, VodKind, military_row_on, person_hr,
};
use crate::hr::print::common::{item_name, position_on};
use crate::print::common::{expect_document, head_signature, org_block, source};
use engine::core_catalogs::PersonData;

pub const TCK_NOTICE_PRINT: &str = "hr.tck_notice_print";

const TCK_NOTICE_TEMPLATE: &str = include_str!("../../../../../templates/tck_notice.typ");

/// «Повідомлення про зміну облікових даних» (додаток 4 Порядку № 1487 у ред. постанови КМУ від
/// 10.12.2025 № 1644): one portrait sheet per row of the document, with the addressee and the 11
/// points of the form (the form has no РНОКПП), signed by the head.
pub struct TckNoticePrint;

/// A sheet of the notice: the items of додаток 4.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct TckSheet {
    items: Value,
}

/// Data for the template of the ТЦК notice.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct TckNoticeData {
    frame: Value,
    org: Value,
    org_address: String,
    number: String,
    date: String,
    subtitle: String,
    tck: String,
    sheets: Vec<Value>,
    deadline: String,
    sent: String,
    registry_ref: String,
    head: Value,
}

impl PrintForm for TckNoticePrint {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            TCK_NOTICE_PRINT,
            "Повідомлення до ТЦК про зміну облікових даних (додаток 4)",
        )
        .document(TCK_NOTICE)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Повідомлення про зміну облікових даних";
        let doc = expect_document(input, title)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let (h, f) = (TckNoticeHeader::F, TckNoticeRow::F);
        let tck = item_name(ctx, doc.header.read(h.tck)?.map(|r| r.id()))?;
        let mut sheets = Vec::new();
        for r in doc.rows(NOTICE_ROWS) {
            let (Some(e), Some(src)) = (r.read(f.employee)?, TckNoticeRow::source_of(r)?) else {
                continue;
            };
            let emp = Employee::load(ctx, &e.id())?;
            let person = emp.person_card(ctx)?;
            // The order, or the change of the card (абз. 14 п. 34): the date of the event and the
            // basis of п. 8.
            let (on, basis) = match src {
                NoticeSource::Order(id) => {
                    let order = ctx.document(&id)?;
                    let on =
                        // saturate: print: a blank event date means the order date
                        crate::hr::documents::tck_notice::event_date(&order)?.unwrap_or(order.date);
                    let basis =
                        format!("наказ № {} від {}", order.number, format::date(order.date));
                    (on, basis)
                }
                NoticeSource::Change { from, kind, .. } => {
                    let basis = change_row(&person, from, kind)?
                        .and_then(|r| r.basis)
                        .filter(|b| !b.trim().is_empty())
                        .unwrap_or_else(|| {
                            format!("картка фізичної особи, зміна від {}", format::date(from))
                        });
                    (from, basis)
                }
            };
            let m = military_row_on(&person, on)?;
            let get = |pick: fn(&MilitaryRowDraft) -> &Option<String>| {
                // saturate: print: a missing or unreadable value prints as a blank cell (the
                // document was checked when posted)
                m.as_ref().and_then(|m| pick(m).clone()).unwrap_or_default()
            };
            let hr = person_hr(&person)?;
            let pget =
                // saturate: print: a missing or unreadable value prints as a blank cell (the
                // document was checked when posted)
                |pick: fn(&PersonHrDraft) -> &Option<String>| pick(&hr).clone().unwrap_or_default();
            let birth = person
                .data
                .read(PersonData::F.birth_date)?
                .map(format::date)
                // saturate: print: a missing or unreadable value prints as a blank cell (the
                // document was checked when posted)
                .unwrap_or_default();
            let position = position_on(ctx, &doc.org, &emp, on)?;
            let at = |p: &str| {
                if position.is_empty() {
                    String::new()
                } else {
                    format!("{p} {position}")
                }
            };
            // A blank event prints as a transfer.
            let event = r.read(f.event)?;
            let change = match (event, src) {
                (_, NoticeSource::Change { from, kind, .. }) => {
                    format!("{} з {}", kind.changed_text(), format::date(from))
                }
                (Some(TckEvent::Hire), _) => format!(
                    "прийнято на роботу з {}{}",
                    format::date(on),
                    at(" на посаду")
                ),
                (Some(TckEvent::Dismissal), _) => {
                    format!("звільнено з роботи {}", format::date(on))
                }
                (Some(TckEvent::Transfer | TckEvent::DataChange) | None, _) => {
                    format!("переведено{} з {}", at(" на посаду"), format::date(on))
                }
            };
            // п. 3 of the form: «Військово-обліковий документ: серія ___ № ____, виданий ___ __
            // 20__ р. (за наявності) ___, (найменування органу, що видав військово-обліковий
            // документ) ___ (час та дата формування)*». The parts follow the order of the form; a
            // document generated in the Реєстр carries its generation date (the footnote «*»).
            let vod_date = m
                .as_ref()
                .and_then(|m| m.vod_date)
                .map(format::date)
                // saturate: print: a missing or unreadable value prints as a blank cell (the
                // document was checked when posted)
                .unwrap_or_default();
            let electronic = m.as_ref().and_then(|m| m.vod_kind) == Some(VodKind::Electronic);
            let number = get(|m| &m.vod_number);
            let vod = [
                m.as_ref()
                    .and_then(|m| m.vod_kind)
                    // saturate: print: a missing or unreadable value prints as a blank cell (the
                    // document was checked when posted)
                    .map_or(String::new(), |k| k.label().to_string()),
                if number.is_empty() {
                    String::new()
                } else {
                    format!("серія та № {number}")
                },
                match (electronic, vod_date.is_empty()) {
                    (_, true) => String::new(),
                    (true, false) => format!("сформовано {vod_date}"),
                    (false, false) => format!("виданий {vod_date}"),
                },
                get(|m| &m.vod_issued_by),
            ]
            .into_iter()
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
            let registered_tck = match m.as_ref().and_then(|m| m.tck) {
                Some(t) => item_name(ctx, Some(t.id()))?,
                None => String::new(),
            };
            sheets.push(data_value(&TckSheet {
                items: json!([
                    ["1. Прізвище, власне ім'я та по батькові (за наявності)", emp.name],
                    ["2. Реєстраційний номер облікового запису в Єдиному державному реєстрі призовників, військовозобов'язаних та резервістів", get(|m| &m.registry_number)],
                    ["3. Військово-обліковий документ", vod],
                    ["4. Номер військово-облікової спеціальності", get(|m| &m.vos)],
                    ["5. Військове звання", get(|m| &m.rank)],
                    ["6. Дата народження", birth],
                    ["7. Зміна облікових даних", change],
                    ["8. Підстава для зміни облікових даних (найменування документа, номер та дата видачі)", basis],
                    ["9. Перебування на військовому обліку (найменування районного (міського) територіального центру комплектування та соціальної підтримки, органу СБУ, відповідного підрозділу розвідувального органу)", registered_tck],
                    ["10. Адреса задекларованого/зареєстрованого місця проживання", pget(|h| &h.address_registered)],
                    ["11. Адреса фактичного місця проживання", pget(|h| &h.address_actual)],
                ]),
            }));
        }
        let method = doc
            .header
            .read(h.method)?
            .map(|m| m.label())
            // saturate: print: a blank method prints as a blank cell of the form
            .unwrap_or_default();
        let sent = doc
            .header
            .read(h.sent_on)?
            .map(|s| format!("Надіслано {} ({method})", format::date(s)))
            // saturate: print: a missing or unreadable value prints as a blank cell (the
            // document was checked when posted)
            .unwrap_or_default();
        let data = data_value(&TckNoticeData {
            frame: data::document_frame(ctx, doc, title),
            org: org_block(&org),
            org_address: org.address.clone(),
            number: doc.number.clone(),
            date: format::date(doc.date),
            subtitle: "Додаток 4 до Порядку організації та ведення військового обліку призовників, військовозобов'язаних та резервістів (постанова КМУ від 30.12.2022 № 1487, у ред. постанови від 10.12.2025 № 1644)".to_string(),
            tck,
            sheets,
            deadline: "Про прийняття на роботу і звільнення — у семиденний строк з дня видання наказу (абз. 5 п. 34 Порядку № 1487); про зміну облікових даних, зокрема місця роботи і посади, — щомісяця до 5 числа (абз. 14 п. 34). Повідомлення через Дію або кабінет персонального обліку паперового примірника не потребує.".to_string(),
            sent,
            // saturate: print: a missing or unreadable value prints as a blank cell (the
            // document was checked when posted)
            registry_ref: doc.header.read(h.registry_ref)?.unwrap_or_default(),
            head: head_signature(&org),
        });
        Ok(source(
            TCK_NOTICE_TEMPLATE,
            data,
            data::document_file_name(title, doc),
        ))
    }
}
