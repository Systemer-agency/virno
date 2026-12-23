//! «Податкова декларація платника єдиного податку» `fop.declaration_form` — наказ Мінфіну від
//! 19.06.2015 № 578 у ред. наказу від 31.01.2025 № 57. Prints the declaration documents (the
//! filed snapshot of rows) and the report `fop.declaration_preview` (any period).

use engine::prelude::*;
use engine::report::{Params, params_object};
use kernel::OnDate;
use kernel::Year;
use print::data::{self, Col, Table};
use print::format;

use engine::typed::{FieldSet, TypedRow};

use crate::documents::fop_declaration::model::{DeclarationHeader, DeclarationTables};
use crate::documents::fop_declaration::{DeclDocType, DeclForm, is_filed};
use crate::documents::{FOP_DECLARATION, LEGAL_DECLARATION};
use crate::domain::calendar;
use crate::domain::decl_period::DeclPeriod;
use crate::model::status::Timeline;
use crate::print::common::payer;
use crate::queries::declaration::{self, Declaration};
use crate::regforms::common::{ESV_CATEGORY, esv_annex_facts};
use crate::reports::params::{DeclarationParams, YearParams};

const DECLARATION_TEMPLATE: &str = include_str!("../../../../templates/declaration.typ");

pub const DECLARATION_FORM: &str = "fop.declaration_form";

/// Registers the form.
/// The form of both declarations (of a ФОП and of a legal entity): a form of two targets.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.print_form(DeclarationForm);
}

/// «Податкова декларація платника єдиного податку».
pub struct DeclarationForm;

impl PrintForm for DeclarationForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            DECLARATION_FORM,
            "Податкова декларація платника єдиного податку",
        )
        .report("fop.declaration_preview")
        .document(FOP_DECLARATION)
        .document(LEGAL_DECLARATION)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        match input {
            PrintInput::CatalogItem(_) => Err(Error::internal(
                "декларація друкується з документа або звіту",
            )),
            PrintInput::Report { params, .. } => {
                let p = params_object(params)?;
                let org = Params(&p).org()?;
                let year_field = YearParams::F.year;
                let year = YearParams::read_draft(&p).strict()?.year;
                let year = calendar::year_of_field(year, year_field.name(), "Вкажіть рік")?;
                let period = DeclarationParams::read_draft(&p)
                    .strict()?
                    .period
                    // saturate: a blank period in the parameters prints the annual declaration
                    .unwrap_or(DeclPeriod::Year);
                let d = declaration::declaration(ctx, &org, year, period)?;
                let annex = annex_of(&d);
                let file = format!("Декларація ЄП {} {}", d.form.code(), d.period_label);
                let what = Printed {
                    kind: "звітна",
                    annex,
                    file,
                };
                declaration_source(ctx, &org, year, period, &d, what)
            }
            PrintInput::Document(doc) => {
                // A declaration not filed prints the current data, as the form shows it after
                // «Заповнити»: a draft saved before a back-dated change of the books must not print
                // the old figures. A filed one prints what was filed.
                let filed = is_filed(ctx, doc)?;
                let mut fresh;
                let doc = if filed {
                    doc
                } else {
                    fresh = doc.clone();
                    match crate::documents::fop_declaration::fill_document(ctx, &mut fresh) {
                        Ok(_) => &fresh,
                        Err(Error::Business(_) | Error::Validation { .. }) => doc,
                        Err(e) => return Err(e),
                    }
                };
                let f = DeclarationHeader::F;
                let year = calendar::year_of_field(
                    doc.header.read(f.year)?,
                    f.year.name(),
                    "Вкажіть рік",
                )?;
                let period = doc
                    .header
                    .read(f.period_type)?
                    .ok_or_else(|| Error::field(f.period_type.name(), "Оберіть звітний період"))?;
                let h = DeclarationHeader::read_draft(&doc.header).strict()?;
                let mut d = declaration::declaration(ctx, &doc.org, year, period)?;
                // The document is the snapshot of what is filed: its rows, flags, КВЕД, annex 1 and
                // deadlines take precedence over the current data.
                let rows = crate::documents::fop_declaration::rows_of(doc)?;
                if !rows.is_empty() {
                    d.rows = rows;
                }
                d.termination = h.termination == Some(true);
                d.to_general = h.to_general == Some(true);
                if let Some(form) = h.form {
                    d.form = form;
                }
                let t = DeclarationTables::F;
                let kveds = doc.table_draft(t.kveds).strict()?;
                if !kveds.is_empty() {
                    d.kveds = kveds
                        .into_iter()
                        .map(|r| {
                            (
                                // saturate: a blank text field of a draft prints blank
                                r.code.unwrap_or_default(),
                                // saturate: a blank text field of a draft prints blank
                                r.name.unwrap_or_default(),
                                r.main == Some(true),
                            )
                        })
                        .collect();
                }
                if let Some(v) = h.submit_by {
                    d.submit = v;
                }
                if let Some(v) = h.pay_by {
                    d.pay = v;
                }
                let mut annex = Vec::new();
                for r in doc.table_draft(t.esv_annex).strict()? {
                    // The rows are written by «Заповнити» with the month of annex 1 (1–12).
                    let wrong = || Error::field(t.esv_annex.name(), "Некоректний місяць додатка 1");
                    let month = u32::try_from(r.month.ok_or_else(wrong)?).map_err(|_| wrong())?;
                    let month = kernel::Month::new(month).map_err(|_| wrong())?;
                    annex.push(AnnexRow {
                        label: Period::from_parts(year, month).label_ua(),
                        month: month.get(),
                        // saturate: a blank field of a draft prints as zero, as the form shows it
                        base: r.base.unwrap_or_default(),
                        // saturate: a blank field of a draft prints as zero, as the form shows it
                        esv: r.esv.unwrap_or_default(),
                    });
                }
                let kind = h
                    .doc_type
                    .map(|t: DeclDocType| t.label().to_lowercase())
                    .unwrap_or_else(|| "звітна".into());
                let file = format!(
                    "Декларація ЄП {} {} {}",
                    doc.number,
                    d.form.code(),
                    d.period_label
                );
                let what = Printed {
                    kind: &kind,
                    annex,
                    file,
                };
                declaration_source(ctx, &doc.org, year, period, &d, what)
            }
        }
    }
}

/// The data for the declaration template.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct DeclarationPrint<'a> {
    frame: Value,
    form_ref: [&'a str; 5],
    title: &'a str,
    subtitle: String,
    head: Vec<Value>,
    kveds_title: &'a str,
    kveds: Value,
    lines: Value,
    months: Value,
    advances: Value,
    /// Annex 1: пп. 7, 8, 8.1 (`[label, value]`).
    annex_head: Vec<Value>,
    annex: Value,
    /// Why the declaration has no annex 1; `None` for a legal entity, whose form has no such annex.
    annex_note: Option<&'static str>,
    /// `[label, date]` pairs (a tuple is a JSON array).
    footer: [(&'a str, String); 2],
    note: &'a str,
    signatures: Vec<Value>,
}

/// Why a FOP's declaration has no annex 1. Annex 1 accompanies the declaration for the year, or for
/// the last period before termination (п. 296.3 ПКУ; примітка 10 до бланка). Such a declaration
/// lacks it because the payer has no months of the single contribution for himself on the
/// simplified system (the exemption from paying for oneself, ч. 4, 6 ст. 4 Закону № 2464-VI:
/// «Додаток 1 … не подається та не заповнюється», примітка 10). `None` for a legal entity (the form
/// J0103509 has no annex 1).
fn annex_absent(d: &Declaration, period: DeclPeriod) -> Option<&'static str> {
    if d.legal {
        None
    } else if period == DeclPeriod::Year || d.termination {
        Some(
            "Додаток 1 не складається: у році немає місяців, за які нараховано єдиний внесок за себе як платника єдиного податку (зокрема звільнення від сплати внеску за себе — ч. 4, 6 ст. 4 Закону № 2464-VI, примітка 10 до бланка)",
        )
    } else {
        Some(
            "Додаток 1 подається з декларацією за рік або за останній період перед державною реєстрацією припинення (п. 296.3 ПКУ, примітка 10 до бланка)",
        )
    }
}

/// A month in п. 9 of annex 1 (ЄСВ за себе): графа 1 «Місяць», графа 2 the base, графа 4 the
/// contribution; графа 3 is the rate of the month ([`EsvAnnex::rates`]).
struct AnnexRow {
    label: String,
    month: u32,
    base: Amount,
    esv: Amount,
}

fn annex_of(d: &Declaration) -> Vec<AnnexRow> {
    d.esv
        .iter()
        .map(|m| AnnexRow {
            label: m.period.label_ua(),
            month: m.period.month(),
            base: m.base,
            esv: m.esv,
        })
        .collect()
}

/// What a print of the declaration shows besides its rows: the type of the declaration («звітна»,
/// «уточнююча»), the months of annex 1 and the file name.
struct Printed<'a> {
    kind: &'a str,
    annex: Vec<AnnexRow>,
    file: String,
}

/// The declaration form from the computed (or filed) declaration.
fn declaration_source(
    ctx: &PrintCtx<'_>,
    org: &Id,
    year: Year,
    period: DeclPeriod,
    d: &Declaration,
    what: Printed<'_>,
) -> Result<PrintSource> {
    let Printed {
        kind: doc_kind,
        annex: annex_rows,
        file: file_name,
    } = what;
    let (name, mut head) = payer(ctx, org, period.end(year))?;
    let title = if d.legal {
        "Податкова декларація платника єдиного податку третьої групи (юридичної особи)"
    } else {
        "Податкова декларація платника єдиного податку — фізичної особи — підприємця"
    };
    let kind = match d.form {
        DeclForm::F0103407 => "податковий (звітний) період — рік",
        DeclForm::J0103509 | DeclForm::F0103309 => "податковий (звітний) період — квартал",
    };
    head.insert(0, json!(["1. Тип декларації", doc_kind]));
    // Uses the wording of the official form (наказ № 578 у ред. № 57).
    head.insert(
        1,
        json!(["2. Звітний (податковий) період", d.period_label.clone()]),
    );
    if !d.legal {
        head.push(json!([
            "8.1 Особливі відмітки: за останній податковий (звітний) період, на який припадає дата державної реєстрації припинення",
            if d.termination { "так" } else { "" }
        ]));
        head.push(json!([
            "8.2 Особливі відмітки: за останній податковий (звітний) період, в якому здійснено перехід на сплату інших податків і зборів",
            if d.to_general { "так" } else { "" }
        ]));
        head.push(json!([
            "9. Фактична чисельність найманих працівників у звітному періоді (осіб)",
            d.employees.to_string()
        ]));
    }
    let t = Timeline::load(ctx, org)?;
    if let Some(s) = t.on(period.end(year)).map(OnDate::into_value) {
        head.push(json!(["Статус", s.label_on(ctx, period.end(year))?]));
    }
    let mut kveds = Table::new(vec![
        Col::center("Код КВЕД"),
        Col::text("Назва", 1),
        Col::short("Основний"),
    ]);
    for (c, n, m) in &d.kveds {
        kveds.row(vec![
            c.clone(),
            n.clone(),
            if *m { "так".into() } else { String::new() },
        ]);
    }
    kveds.fit_width(data::PORTRAIT_WIDTH_MM);
    let mut lines = Table::new(vec![
        Col::center("Рядок"),
        Col::text("Показник", 1),
        Col::number("Сума, грн"),
    ])
    .numbers();
    for l in d.rows.lines() {
        let text = if l.value.is_zero() {
            String::new()
        } else {
            format::amount(l.value)
        };
        // Prints the number of the line as the form does (J0103509: «1»).
        lines.row(vec![l.number.to_string(), l.label.to_string(), text]);
    }
    lines.fit_width(data::PORTRAIT_WIDTH_MM);
    let months = if d.ml_months.is_empty() {
        Value::Null
    } else {
        let mut m = Table::new((1..=12).map(|i| Col::center(&format!("{i:02}"))).collect());
        m.row(
            (1..=12u32)
                .map(|i| {
                    if d.ml_months.contains(&i) {
                        "Х".to_string()
                    } else {
                        String::new()
                    }
                })
                .collect(),
        );
        m.fit_width(data::PORTRAIT_WIDTH_MM);
        m.to_json()
    };
    // розд. II / III: авансові внески 1 / 2 групи за кварталами (графи 1–4 бланка), як у XML
    let advances = if d.advances.is_empty() {
        Value::Null
    } else {
        let mut t = Table::new(vec![
            Col::text("Група", 1),
            Col::number("I квартал"),
            Col::number("II квартал"),
            Col::number("III квартал"),
            Col::number("IV квартал"),
        ])
        .numbers();
        for group in [1u8, 2] {
            let of = |q: u32| {
                d.advances
                    .iter()
                    .find(|a| a.group == group && a.quarter == q)
                    .map(|a| format::amount(a.amount))
                    // saturate: a declaration without advances prints none
                    .unwrap_or_default()
            };
            if d.advances.iter().any(|a| a.group == group) {
                t.row(vec![format!("Група {group}"), of(1), of(2), of(3), of(4)]);
            }
        }
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        t.to_json()
    };
    // The додаток 1 printout (пп. 7, 8, 8.1 and п. 9 by the графи of the form) has the same п. 8
    // and графа 3 as the XML (`regforms::common::esv_annex_facts`). The months printed are those of
    // the filed document (its annex) or of the computed declaration.
    let annex_months: Vec<kernel::Period> = annex_rows
        .iter()
        .map(|r| {
            kernel::Month::new(r.month)
                .map(|m| Period::from_parts(year, m))
                .map_err(|e| Error::internal(e.to_string()))
        })
        .collect::<Result<_>>()?;
    let facts = esv_annex_facts(ctx, org, year, period, &annex_months)?;
    let (annex_head, annex, annex_note) = match &facts {
        Some(f) => {
            // The main class of the declaration (п. 7), as HKVED of the XML.
            let main = match d.kveds.iter().find(|(_, _, m)| *m).or(d.kveds.first()) {
                Some((c, _, _)) => c.clone(),
                None => String::new(),
            };
            let head = vec![
                json!(["7. Код основного виду економічної діяльності", main]),
                json!([
                    "8. Період перебування фізичної особи – підприємця на спрощеній системі оподаткування",
                    format!("з {} по {}", format::date(f.from), format::date(f.to))
                ]),
                json!([
                    "8.1 Код категорії застрахованої особи",
                    ESV_CATEGORY.to_string()
                ]),
            ];
            let mut a = Table::new(vec![
                Col::short("Місяць"),
                Col::number(
                    "Самостійно визначена сума доходу, на яку нараховується єдиний внесок з урахуванням максимальної величини",
                ),
                Col::number("Розмір єдиного внеску, відсоток"),
                Col::number(
                    "Сума єдиного внеску, яка підлягає сплаті на небюджетні рахунки, за даними звітного (податкового) періоду (графа 2 × графа 3)",
                ),
            ])
            .numbers();
            let (mut b, mut e) = (Amount::ZERO, Amount::ZERO);
            for m in &annex_rows {
                // The lines of п. 9 are the months of the period of п. 8, as in the XML.
                let Some((_, r)) = f.rates.iter().find(|(month, _)| *month == m.month) else {
                    continue;
                };
                let rate = format::decimal(r.value(), 2, 2);
                b += m.base;
                e += m.esv;
                a.row(vec![
                    m.label.clone(),
                    format::amount(m.base),
                    rate,
                    format::amount(m.esv),
                ]);
            }
            a.bold_row(vec![
                "Усього".into(),
                format::amount(b),
                "Х".into(),
                format::amount(e),
            ]);
            a.fit_width(data::PORTRAIT_WIDTH_MM);
            (head, a.to_json(), None)
        }
        // Without annex 1, the printout says why instead of leaving it out silently.
        None => (Vec::new(), Value::Null, annex_absent(d, period)),
    };
    let subtitle = format!("{} ({kind}; форма {})", d.period_label, d.form.code());
    let frame = data::report_frame(title, &subtitle, false);
    // The signatories of the form are the same persons the XML names (`HBOS`, `HBUH`): for a legal
    // entity, the head and the chief accountant.
    let signatures = if d.legal {
        let accountant = ctx.organization(org, period.end(year))?.accountant_name;
        vec![
            data::signature(
                "Керівник платника податку або уповноважена особа",
                "",
                &name,
            ),
            data::signature(
                "Головний бухгалтер або особа, яка відповідає за ведення бухгалтерського обліку",
                "",
                &accountant,
            ),
        ]
    } else {
        vec![data::signature(
            "Фізична особа — платник податку або уповноважена особа",
            "",
            &name,
        )]
    };
    let data = serde_json::to_value(DeclarationPrint {
        frame,
        form_ref: [
            "ЗАТВЕРДЖЕНО",
            "наказом Міністерства фінансів України",
            "19 червня 2015 року № 578",
            "(у редакції наказу Міністерства фінансів України",
            "від 31 січня 2025 року № 57)",
        ],
        title,
        subtitle,
        head,
        // J0103509 has them in розд. I ряд. 4, a FOP form in рядок 10.
        kveds_title: if d.legal {
            "Розділ I, рядок 4. Код виду економічної діяльності (КВЕД)"
        } else {
            "Рядок 10. Види підприємницької діяльності у звітному періоді"
        },
        kveds: kveds.to_json(),
        lines: lines.to_json(),
        months,
        advances,
        annex_head,
        annex,
        annex_note,
        footer: [
            ("Граничний строк подання", format::date(d.submit)),
            ("Граничний строк сплати", format::date(d.pay)),
        ],
        note: if d.legal {
            "Суми — у гривнях з копійками; порожні рядки не заповнюються. Рядки 9 і 20 — з поданої декларації за попередній звітний період; рядки 13–18 і 22–25 заповнюються лише в уточнюючій декларації."
        } else {
            "Суми — у гривнях з копійками; порожні рядки не заповнюються. Рядки 13 і 24 — з поданої декларації за попередній звітний період."
        },
        signatures,
    })?;
    Ok(PrintSource::new(DECLARATION_TEMPLATE, data, file_name))
}
