//! «Акт про початок використання необоротних активів у неоподатковуваних операціях», the print form
//! of «Використання необоротних активів у неоподатковуваних операціях» (`assets.untaxed_use`), is
//! the primary document that fixes the date the actual use starts (абз. 9 п. 198.5 ПКУ). There is
//! no standard form: the act has the mandatory details of Art. 9 of Law 996-XIV: the enterprise
//! with its ЄДРПОУ code and the director's «ЗАТВЕРДЖУЮ», the number and date, the content of the
//! operation (the kind of supplies, the basis, the date), the objects with their inventory numbers,
//! accounts, residual values at the start of the month (the base of п. 189.1 ПКУ) and the
//! compensating liabilities, and the signatures of the commission, the materially responsible
//! person and the chief accountant.

use engine::prelude::*;
use engine::typed::FieldSet;
use print::data::{self, Align, Col, Signature, Table};
use print::format;
use serde::Serialize;

use crate::documents::UNTAXED_USE;
use crate::documents::asset_untaxed_use::{UntaxedKind, UntaxedUseHeader, UntaxedUseTables};
use crate::print::common::{
    ASSETS_TYP, ASSETS_TYP_PATH, Approve, COMMISSION_ORDER, Obj, approve, commission_signatures,
    expect_document, number_or_blank,
};

/// The data of the form (`untaxed_use_act.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UntaxedUseData {
    frame: Value,
    org: engine::Party,
    approve: Approve,
    number: String,
    date: String,
    what: &'static str,
    info: [[String; 2]; 3],
    intro: String,
    objects: Table,
    count: usize,
    conclusion: String,
    commission: Vec<Value>,
    responsible: [Value; 1],
    accounting_note: &'static str,
    chief_accountant: [Value; 1],
    comment: String,
}

/// Code of the form.
pub const UNTAXED_USE_ACT: &str = "assets.untaxed_use_act";

const TEMPLATE: &str = include_str!("../../../../templates/untaxed_use_act.typ");
const TITLE: &str =
    "Акт про початок використання необоротних активів у неоподатковуваних операціях";
/// The list of print forms shows the title of the form itself, so the list and the form carry the
/// same full name.
const LABEL: &str = TITLE;

/// «Акт про початок використання необоротних активів у неоподатковуваних операціях».
pub struct UntaxedUseAct;

/// What the commission states, by the kind of the supplies.
fn conclusion(kind: Option<UntaxedKind>, date: &str) -> String {
    let (supplies, norm, reason) = match kind {
        Some(UntaxedKind::Exempt) => (
            "операціях, звільнених від оподаткування ПДВ",
            "пп. «б» п. 198.5",
            "09",
        ),
        Some(UntaxedKind::NotObject) | None => (
            "операціях, що не є об'єктом оподаткування ПДВ або місце постачання яких розташоване за межами митної території України",
            "пп. «а» п. 198.5",
            "08",
        ),
    };
    format!(
        "Висновок комісії: об'єкти з {date} використовуються в {supplies}. За об'єктами, придбаними або виготовленими з ПДВ, нараховуються податкові зобов'язання за {norm} ПКУ від балансової (залишкової) вартості на початок місяця (п. 189.1 ПКУ) і складається зведена податкова накладна з типом причини {reason}, код 1, не пізніше останнього дня місяця."
    )
}

impl PrintForm for UntaxedUseAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(UNTAXED_USE_ACT, LABEL)
            .document(UNTAXED_USE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, LABEL)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let mut objects = Table::new(vec![
            Col::fixed("№ з/п", 10, Align::Center),
            Col::text("Найменування об'єкта", 1),
            Col::fixed("Інвентарний номер", 22, Align::Center),
            Col::fixed("Рахунок, субрахунок", 20, Align::Center),
            Col::fixed(
                "Залишкова вартість на початок місяця, грн",
                32,
                Align::Right,
            ),
            Col::fixed("ПЗ за п. 198.5 ПКУ, грн", 28, Align::Right),
        ])
        .size(75)
        .numbers();
        let rows = doc.table_draft(UntaxedUseTables::F.assets).strict()?;
        for (i, row) in rows.into_iter().enumerate() {
            let Some(asset) = row.asset else {
                continue;
            };
            let obj = Obj::load(ctx, &asset.id())?;
            objects.row(vec![
                (i + 1).to_string(),
                obj.name,
                obj.inventory,
                obj.account,
                // saturate: a draft row without its base yet prints a blank cell
                row.base.map(format::amount).unwrap_or_default(),
                // saturate: a row without VAT (nothing to compensate) prints a blank cell
                row.vat.map(format::amount).unwrap_or_default(),
            ]);
        }
        let count = objects.rows.len();
        objects.fit_width(data::PORTRAIT_WIDTH_MM);
        let h = UntaxedUseHeader::read_draft(&doc.header).strict()?;
        // saturate: a draft without the kind prints a blank to fill in
        let kind_label = h.kind.map_or("", UntaxedKind::label);
        let date = format::date(doc.date);
        let data = UntaxedUseData {
            frame: data::document_frame(ctx, doc, TITLE),
            approve: approve(&org),
            number: number_or_blank(doc),
            date: format::date_long(doc.date),
            what: "про початок використання необоротних активів у неоподатковуваних операціях",
            info: [
                ["Вид операцій".into(), kind_label.to_string()],
                ["Дата початку використання".into(), date.clone()],
                // saturate: with no basis entered, prints a blank to fill in
                ["Підстава".into(), h.reason.unwrap_or_default()],
            ],
            intro: format!(
                "Комісія, призначена {COMMISSION_ORDER}, розглянула використання об'єктів і встановила таке:"
            ),
            objects,
            count,
            conclusion: conclusion(h.kind, &date),
            commission: commission_signatures(),
            responsible: [Signature::new(
                "Матеріально відповідальна особа",
                "",
                &engine::kernel::SignatoryName::BLANK,
            )
            .to_json()],
            accounting_note: "Відмітка бухгалтерії: податкові зобов'язання за п. 198.5 ПКУ нараховано.",
            chief_accountant: [Signature::new(
                "Головний бухгалтер",
                "Головний бухгалтер",
                &org.accountant_name,
            )
            .to_json()],
            comment: doc.comment.clone(),
            org,
        };
        Ok(data::source(
            TEMPLATE,
            &data,
            data::document_file_name("Акт про використання в неоподатковуваних операціях", doc),
        )?
        .with_file(ASSETS_TYP_PATH, ASSETS_TYP))
    }
}
