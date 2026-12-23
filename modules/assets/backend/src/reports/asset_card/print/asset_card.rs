//! «Інвентарна картка обліку основних засобів» — форма № ОЗ-6 за зразком типової (Наказ Мінстату
//! України від 29.12.1995 № 352 втратив чинність, наказ Держстату від 22.10.2021 № 266, п. 2), the
//! default print form of the report «Картка необоротного активу» (`assets.card`): one asset on a
//! date. An intangible asset (121–127) is printed as «Інвентарна картка обліку об'єкта права
//! інтелектуальної власності у складі нематеріальних активів», типова форма № НА-2 (наказ
//! Міністерства фінансів України від 22.11.2004 № 732). That card shows the term of the right by
//! the title document instead of the serial number, «введення в господарський оборот» and the tax
//! group of ПКУ п. 138.3.4.
//!
//! Mandatory details: the title with the card number (the inventory number) and the date, the
//! enterprise with its ЄДРПОУ code, the object (name, inventory and serial numbers, description,
//! accounts of the asset, its depreciation and expenses), its commissioning (date, document, place
//! of use, materially responsible person), the accounting and tax depreciation terms (methods,
//! useful lives, residual values, the annual rate and the monthly amount for the straight-line
//! method, the tax group of ПКУ п. 138.3.3), the values on the date, the history of the object
//! (columns 1–7) and its disposal, the signatures of the person who keeps the card and of the chief
//! accountant.

use engine::assets::FixedAssetData;
use engine::prelude::*;
use engine::typed::{FieldSet, Operation};
use kernel::{Percent, Rounding};
use print::data::{self, Align, Col, PersonLine, Signature, Table};
use print::format;
use serde::Serialize;

use crate::documents::COMMISSIONING;
use crate::documents::asset_commissioning::CommissioningHeader;
use crate::documents::asset_disposal::{DisposalHeader, DisposalOp, DisposalOpKind};
use crate::domain::accrual::months_used;
use crate::domain::method::Method;
use crate::domain::term::Months;
use crate::model::AssetCard;
use crate::model::catalogs::fixed_asset::DepreciationFields;
use crate::print::common::{
    ASSETS_TYP, ASSETS_TYP_PATH, account_text, form_ref, method_text, na_form_ref, tax_method_text,
};
use crate::queries::history::{self, HistoryLine};
use crate::queries::state;
use crate::reports::asset_card::ASSET_CARD;
use crate::reports::asset_card::AssetCardParams;
use crate::reports::read_params;

/// Code of the form.
pub const ASSET_CARD_FORM: &str = "assets.card";

const TEMPLATE: &str = include_str!("../../../../templates/asset_card.typ");
const TITLE: &str = "Інвентарна картка обліку основних засобів";
/// The card of an intangible asset (типова форма № НА-2, наказ Мінфіну від 22.11.2004
/// № 732).
const TITLE_NA: &str = "Інвентарна картка обліку об'єкта права інтелектуальної власності у складі нематеріальних активів";
const LABEL: &str = "Інвентарна картка ОЗ / НМА";

/// «Інвентарна картка обліку основних засобів» (ОЗ-6).
pub struct InventoryCard;

/// The data of the card (`asset_card.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CardData {
    frame: Value,
    form_ref: Value,
    use_title: &'static str,
    org: engine::Party,
    title: String,
    subtitle: String,
    opened: String,
    object: Vec<Value>,
    #[serde(rename = "use")]
    use_rows: Vec<Value>,
    depreciation: Vec<Value>,
    tax: Vec<Value>,
    values: Table,
    values_title: String,
    moves: Table,
    moves_count: usize,
    disposal: Vec<Value>,
    signatures: [Value; 2],
}

fn pair(label: &str, value: impl Into<String>) -> Value {
    json!([label, value.into()])
}

/// Status of the asset on the date as printed.
fn status_text(usage: &state::Usage) -> String {
    if usage.in_use {
        "В експлуатації".to_string()
    } else if let Some((on, _)) = usage.held_for_sale {
        format!("Утримується для продажу з {}", format::date(on))
    } else if let Some((on, _)) = usage.disposed {
        format!("Вибув {}", format::date(on))
    } else {
        "Не введений в експлуатацію".to_string()
    }
}

/// Graphs of the history table.
fn moves_table(lines: &[HistoryLine]) -> Table {
    // The widths are fixed (175 mm in total); the operation column takes the rest.
    let mut t = Table::new(vec![
        Col::fixed("Дата", 17, Align::Center),
        Col::fixed("Документ", 21, Align::Center),
        Col::text("Операція", 1),
        Col::fixed("Первісна вартість, грн", 22, Align::Right),
        Col::fixed("Знос, грн", 20, Align::Right),
        Col::fixed("Залишкова вартість, грн", 22, Align::Right),
        Col::fixed("Амортизація (податковий облік), грн", 24, Align::Right),
    ])
    .size(75)
    .numbers();
    for l in lines {
        t.row(vec![
            format::date(l.date),
            l.number.clone(),
            l.operation.clone(),
            format::amount_or_blank(l.cost),
            format::amount_or_blank(l.depreciation),
            format::amount(l.book_value),
            format::amount_or_blank(l.tax),
        ]);
    }
    let tot = history::totals(lines);
    t.bold_row(vec![
        String::new(),
        String::new(),
        "Сальдо на дату картки".to_string(),
        format::amount(tot.cost),
        format::amount(tot.depreciation),
        format::amount(tot.book_value()),
        format::amount(tot.tax),
    ]);
    t.fit_width(data::PORTRAIT_WIDTH_MM);
    t
}

impl PrintForm for InventoryCard {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(ASSET_CARD_FORM, LABEL)
            .report(ASSET_CARD)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Report { params, .. } = input else {
            return Err(Error::internal(
                "«Інвентарна картка ОЗ» друкується зі звіту «Картка необоротного активу»",
            ));
        };
        let p: AssetCardParams = read_params(params)?;
        let (org_id, asset, date) = (p.org.id(), p.asset, p.date);
        let card = AssetCard::load(ctx, &org_id, asset)?;
        let item = ctx.catalog_item(&asset.id())?;
        let core = FixedAssetData::read_draft(&item.data).strict()?;
        let org = ctx.organization(&org_id, date)?;
        let mnma = crate::model::policy::AssetsPolicy::from_policy(&ctx.policy(&org_id, date)?)?
            .mnma_method;
        let at = MomentBound::end_of_day(date);
        let usage = state::usage(ctx, &org_id, asset, at)?;
        let b = state::balances(ctx, &org_id, &card, at)?;
        let lines = history::history(ctx, &org_id, &card, date)?;
        let tot = history::totals(&lines);

        let intangible = card.is_intangible();
        // The cost address in effect on the date of the card.
        let expense = card.for_period(Period::of(date)).expense;
        let expense_item = match expense
            .analytics
            .get(<engine::kinds::ExpenseItem as engine::typed::Kind>::CODE)
        {
            Some(id) => ctx.repr(&id.to_string())?,
            None => String::new(),
        };
        let mut object = vec![
            pair("Найменування об'єкта", card.name.clone()),
            pair("Інвентарний номер", card.inventory_number.trim()),
        ];
        if intangible {
            let term = DepreciationFields::read_draft(&item.data)
                .strict()?
                .legal_term_months
                .map(|m| format!("{m} міс."))
                .unwrap_or_else(|| "не встановлено".to_string());
            object.push(pair(
                "Строк дії права за правовстановлюючим документом",
                term,
            ));
        } else {
            object.push(pair(
                "Заводський номер",
                // saturate: a blank text field of a draft prints blank, to be filled in by hand
                core.serial_number.clone().unwrap_or_default().trim(),
            ));
        }
        object.extend([
            pair(
                "Опис (індивідуальні ознаки об'єкта)",
                // saturate: a blank text field of a draft prints blank, to be filled in by hand
                core.description.clone().unwrap_or_default().trim(),
            ),
            pair("Рахунок обліку", account_text(ctx, card.account.code())?),
            pair(
                "Рахунок зносу",
                account_text(ctx, card.class.depreciation_account.code())?,
            ),
            pair(
                "Рахунок витрат на амортизацію",
                account_text(ctx, expense.account.code())?,
            ),
            pair("Стаття витрат", expense_item),
        ]);

        let (mut location, mut responsible, mut commissioned_doc) =
            (String::new(), String::new(), String::new());
        if let Some(id) = usage.commissioned_by {
            // saturate: a document without a title (deleted) shows blank
            commissioned_doc = ctx.document_title(&id)?.unwrap_or_default();
            if let Some(doc) = ctx.document_opt(&id)?
                && doc.doc_type == COMMISSIONING
            {
                let h = CommissioningHeader::read_draft(&doc.header).strict()?;
                if let Some(d) = h.location {
                    location = ctx.repr(&d.id().to_string())?;
                }
                // The person of the commissioning, with their position on the date of the card.
                responsible = PersonLine::of(
                    engine::people::signatory_of(ctx, h.responsible, date)?.as_ref(),
                )
                .to_string();
            }
        }
        // saturate: a blank date in a draft prints blank
        let commissioned_on = usage.commissioned_on.map(format::date).unwrap_or_default();
        let months = usage
            .commissioned_on
            .filter(|_| usage.in_use && !card.class.one_off)
            .map(|d| months_used(d, Period::of(date)).to_string())
            // saturate: a card not in use prints no months of use
            .unwrap_or_default();
        let (put_in, put_in_doc) = if intangible {
            (
                "Дата введення в господарський оборот",
                "Документ про введення в господарський оборот",
            )
        } else {
            (
                "Дата введення в експлуатацію",
                "Документ про введення в експлуатацію",
            )
        };
        let use_rows = vec![
            pair(put_in, commissioned_on.clone()),
            pair(put_in_doc, commissioned_doc),
            pair("Місце експлуатації (підрозділ)", location),
            pair("Матеріально відповідальна особа", responsible),
            pair("Стан об'єкта на дату картки", status_text(&usage)),
            pair("Місяців нарахування амортизації на дату", months),
        ];

        let one_off = card.class.one_off;
        let life = |l: u32| {
            if one_off || l == 0 {
                "—".to_string()
            } else {
                l.to_string()
            }
        };
        let residual = |r: Amount| {
            if one_off {
                "—".to_string()
            } else {
                format::amount(r)
            }
        };
        let mut depreciation = vec![
            pair("Метод амортизації", method_text(&card, mnma)),
            pair("Строк корисного використання, міс.", life(card.life.get())),
            pair("Ліквідаційна вартість, грн", residual(card.residual)),
        ];
        if !one_off && card.method == Method::StraightLine && !card.life.is_zero() {
            // Straight line: annual rate 12 / life × 100% (the 1 200 months of 100 years of 12
            // months over the useful life), monthly (cost − residual) / life.
            let rate = Months::of_years(100)
                .exact()
                .checked_div(card.life.exact())
                // saturate: a card without a useful life prints no rate
                .map_or(Percent::default(), |r| Percent::new(r.decimal()));
            depreciation.push(pair(
                "Річна норма амортизації",
                format!("{}%", format::decimal(rate.value(), 2, 2)),
            ));
            let base = if tot.cost.is_positive() {
                tot.cost
            } else {
                b.cost
            };
            if base.is_positive()
                && let Some(monthly) = (base - card.residual)
                    .exact()
                    .checked_div(card.life.exact())
                    .map(|m| m.round(Rounding::Kopeck))
            {
                depreciation.push(pair(
                    "Сума амортизації за місяць, грн",
                    format::amount(monthly),
                ));
            }
        }
        let tax = vec![
            pair(
                if intangible {
                    "Група (п. 138.3.4 ПКУ)"
                } else {
                    "Група (п. 138.3.3 ПКУ)"
                },
                card.tax_group.label,
            ),
            pair("Метод амортизації", tax_method_text(&card, mnma)),
            pair(
                "Строк корисного використання, міс.",
                life(card.tax_life.get()),
            ),
            pair("Ліквідаційна вартість, грн", residual(card.tax_residual)),
        ];

        let mut values = Table::new(vec![
            Col::text("Показник", 1),
            Col::number("Бухгалтерський облік, грн"),
            Col::number("Податковий облік, грн"),
        ]);
        values.row(vec![
            "Первісна вартість".to_string(),
            format::amount(b.cost),
            format::amount(b.tax_cost),
        ]);
        values.row(vec![
            "Сума зносу (накопичена амортизація)".to_string(),
            format::amount(b.accumulated),
            format::amount(b.tax_accumulated),
        ]);
        if !b.held_for_sale.is_zero() {
            values.row(vec![
                "Утримується для продажу (рахунок 286)".to_string(),
                format::amount(b.held_for_sale),
                String::new(),
            ]);
        }
        values.bold_row(vec![
            "Залишкова вартість".to_string(),
            format::amount(b.carrying_amount()),
            format::amount(b.tax_book_value()),
        ]);
        values.fit_width(data::PORTRAIT_WIDTH_MM);

        let disposal = match usage.disposed.filter(|_| !usage.on_balance()) {
            Some((on, doc)) => {
                let kind = match ctx.document_opt(&doc)? {
                    Some(d) => DisposalHeader::read_draft(&d.header)
                        .strict()?
                        .kind
                        .as_ref()
                        .map(DisposalOp::draft_kind),
                    None => None,
                };
                vec![
                    pair("Дата вибуття", format::date(on)),
                    // saturate: a document without a title (deleted) shows blank
                    pair("Документ", ctx.document_title(&doc)?.unwrap_or_default()),
                    pair(
                        "Вид вибуття",
                        match kind {
                            Some(DisposalOpKind::Sale) => "Продаж",
                            Some(DisposalOpKind::Liquidation) | None => "Ліквідація",
                        },
                    ),
                ]
            }
            None => Vec::new(),
        };

        let number = card.inventory_number.trim().to_string();
        let caption = match (number.is_empty(), intangible) {
            (true, false) => TITLE.to_string(),
            (true, true) => TITLE_NA.to_string(),
            (false, false) => format!("Інвентарна картка № {number} обліку основних засобів"),
            (false, true) => format!(
                "Інвентарна картка № {number} обліку об'єкта права інтелектуальної власності у складі нематеріальних активів"
            ),
        };
        let opened = usage
            .commissioned_on
            .map(format::date_long)
            // saturate: a card not in use prints no months of use
            .unwrap_or_default();
        let file_name = format!(
            "Інвентарна картка {} {} на {}",
            if number.is_empty() { "" } else { &number },
            card.name,
            format::date(date)
        );
        let data = CardData {
            frame: data::report_frame(&caption, &format!("на {}", format::date(date)), false),
            form_ref: if intangible {
                na_form_ref("НА-2")
            } else {
                form_ref("ОЗ-6")
            },
            use_title: if intangible {
                "2. Введення в господарський оборот"
            } else {
                "2. Введення в експлуатацію"
            },
            title: caption,
            subtitle: format!("станом на {}", format::date_long(date)),
            opened,
            object,
            use_rows,
            depreciation,
            tax,
            values,
            values_title: format!("Вартість об'єкта на {}", format::date(date)),
            moves: moves_table(&lines),
            moves_count: lines.len(),
            disposal,
            signatures: [
                Signature::new(
                    "Картку склав",
                    "Бухгалтер",
                    &engine::kernel::SignatoryName::BLANK,
                )
                .to_json(),
                Signature::new("Перевірив", "Головний бухгалтер", &org.accountant_name).to_json(),
            ],
            org,
        };
        Ok(data::source(TEMPLATE, &data, file_name)?.with_file(ASSETS_TYP_PATH, ASSETS_TYP))
    }
}
