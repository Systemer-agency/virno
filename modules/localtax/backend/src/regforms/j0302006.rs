//! J0302006 «Податкова декларація екологічного податку» з додатком 1 J0320106 «Розрахунок за викиди
//! забруднюючих речовин в атмосферне повітря стаціонарними джерелами забруднення» (наказ Мінфіну
//! від 17.08.2015 № 715 у ред. наказу від 07.09.2023 № 488): filed quarterly where the sources are
//! (п. 250.1, 250.2 ПКУ), with an annex for every source.
//!
//! The form changed under наказ Мінфіну від 08.06.2026 № 300 (ОВУ від 10.07.2026): from the IV
//! quarter of 2026 (п. 46.6 ПКУ) the return is due on the new form, but the ДПС has not published
//! its XSD, so the file is still J0302006, with a warning.

use engine::prelude::*;
use regforms::forms::{Dec2, Fixed, Int, J0302006, J0302006Required, J0320106, J0320106Required};
use regforms::{Check, FillRequest, Filled, FormData, FormPackage};

use super::common::{self, NEW_BLANK_XSD_CHECKED, community_of, quarter_docs, to_office_of};
use engine::typed::{FieldSet, Kind, Ref};

use crate::documents::eco_tax_calc::{EcoTaxCalc, EcoTaxHeader, EcoTaxTables};
use crate::model::catalogs::{EmissionSource, EmissionSourceData};

pub const FORM: &str = "J0302006";
pub const ANNEX_AIR: &str = "J0320106";

pub fn package() -> FormPackage {
    FormPackage::new(FORM).own_calendar()
        .norm("наказ Мінфіну від 17.08.2015 № 715 у ред. наказу від 07.09.2023 № 488; ПКУ розділ VIII")
        .periods(&[regforms::InYear::Quarter])
        .valid_from(kernel::period!(2024, 3))
        // The form of наказ № 300 (from IV quarter 2026) has no XSD.
        .pending_edition(regforms::PendingEdition {
            act: "наказ Мінфіну від 08.06.2026 № 300 (Офіційний вісник України від 10.07.2026)".into(),
            published: kernel::date!(2026, 7, 10),
            first_period: Period::of(kernel::date!(2026, 12, 1)),
            changes: "У новому бланку є позначка «резидент Дефенс Сіті», у рядку 2 немає коду за КАТОТТГ, додатки 1–6 викладено в новій редакції (у додатку 1 — «резидент Дефенс Сіті» і код пільги), рядки 4.1–4.4 посилаються на нові рядки додатків; у J0302006 позначки й коду пільги немає, а код КАТОТТГ у заголовку ця схема вимагає.".into(),
            checked: NEW_BLANK_XSD_CHECKED.into(),
        })
        .annex(ANNEX_AIR)
        .keyed_by(&["community"])
        .param(common::community_param())
        .check(Check::new(
            "R041G3 = sum(J0320106.R004G5)",
            "Рядок 4.1 = сума рядків 4 додатків 1",
        ))
}

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<regforms::RegForms>(regforms::registry::form(package(), fill));
}

fn fill(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    let mut errors = Vec::new();
    let community = community_of(ctx, req, &mut errors)?;
    Error::check(errors)?;
    let Some(community) = community else {
        return Err(Error::internal("громаду не прочитано"));
    };
    let to = req.period.last_day();
    let from = Period::of(to).quarter_start().first_day();
    let docs = quarter_docs::<EcoTaxCalc>(ctx, &req.org, from, to)?;
    // The program does not build the annexes for discharges, waste and radioactive waste (J0320206
    // …) yet. Without them the return would understate the tax, so the program refuses, naming the
    // document, instead of making an incomplete file.
    for doc in &docs {
        let other = !doc
            .table_draft(EcoTaxTables::F.discharges)
            .strict()?
            .is_empty()
            || !doc
                .table_draft(EcoTaxTables::F.waste_placement)
                .strict()?
                .is_empty()
            || !doc
                .table_draft(EcoTaxTables::F.radiation_sources)
                .strict()?
                .is_empty();
        if other {
            return Err(Error::field(
                "period",
                format!(
                    "Розрахунок екологічного податку № {} від {} має скиди, відходи чи джерела іонізуючого випромінювання: додатки декларації за ними (ст. 245–249 ПКУ) програма ще не формує — податок нараховано, декларацію подайте з цими додатками окремо",
                    doc.number,
                    kernel::format_date_ua(doc.date)
                ),
            ));
        }
    }
    let mut annexes = Vec::new();
    let mut total = Amount::ZERO;
    for source in ctx.catalog_items(EmissionSource::CODE, Some(&req.org))? {
        let card = source.data_draft::<EmissionSourceData>().strict()?;
        if card.community != Some(community.id) {
            continue;
        }
        let num = super::common::next_annex_number(&annexes)?;
        // The place of the source; without its own code, the community's code.
        // saturate: a card without its own КАТОТТГ takes the community's
        let ato = card.katottg.unwrap_or(community.katottg);
        let mut a = J0320106::new(J0320106Required {
            HNY: Int::from(req.sequence),
            HNUM: Int::from(num),
            HKATOTTG1: ato.as_str().to_string(),
        });
        let mut row = 0u32;
        let mut sum = Amount::ZERO;
        let source_ref = Some(Ref::<EmissionSource>::new(source.id));
        for doc in docs
            .iter()
            // saturate(input): `fill` reads a form, a card or a draft before it is saved; the
            // generic check on save reports a malformed field
            .filter(|d| EcoTaxHeader::read_draft(&d.header).value.source == source_ref)
        {
            for r in doc.table_draft(EcoTaxTables::F.emissions).strict()? {
                // saturate: a blank amount of a row is left empty in the return
                let amount = r.amount.unwrap_or_default();
                // CO₂ within 500 т a year is not taxed and not declared (п. 240.7 ПКУ)
                if amount.is_zero() {
                    continue;
                }
                let Some(p) = r.pollutant else {
                    continue;
                };
                let code = ctx.catalog_item(&p.id())?.code;
                row += 1;
                a.T1RXXXXG2S.set(row, code.as_str());
                // The row's volume in tonnes (DGdecimal6). A blank one counts as 0; a posted
                // document has its volumes (the invariants of `EcoTaxCalc`).
                // saturate: a blank row volume is left empty in the return
                let volume = r.volume.unwrap_or_default().value().decimal();
                let volume = Fixed::<6>::exact(volume).ok_or_else(|| {
                    Error::business(format!(
                        "Обсяг викиду «{code}» ({volume} т) має більше 6 знаків після коми: J0320106 приймає тонни з 6 знаками"
                    ))
                })?;
                a.T1RXXXXG3.set(row, volume);
                if let Some(rate) = r.rate {
                    // The form's rate is DGdecimal2: грн/т, to the kopeck.
                    a.T1RXXXXG4
                        .set(row, Dec2::from(Amount::new(rate.value().decimal())));
                }
                a.T1RXXXXG5.set(row, Dec2::from(amount));
                sum += amount;
            }
        }
        if row == 0 {
            continue;
        }
        a.HKATOTTG = Some(community.katottg.as_str().to_string());
        a.R004G5 = nonzero(sum);
        total += sum;
        annexes.push(FormData::from(a).with_doc_count(num));
    }
    if annexes.is_empty() {
        return Err(Error::business(format!(
            "У громаді «{}» немає проведених розрахунків екологічного податку організації за {}: спершу проведіть «Розрахунок екологічного податку»",
            community.name,
            req.period.label()
        )));
    }
    let mut main = J0302006::new(J0302006Required {
        HNUM: Int::from(req.sequence),
    });
    main.HKATOTTG = Some(community.katottg.as_str().to_string());
    main.R041G3 = nonzero(total);
    main.R005G1 = Some(Int::from(annexes.len()));
    let mut filled = Filled::new(main);
    for a in annexes {
        filled = filled.annex(a);
    }
    Ok(to_office_of(ctx, &community, filled))
}

/// An amount of the form: a zero is not written (as in `common::nonzero`).
fn nonzero(a: Amount) -> Option<Dec2> {
    (!a.is_zero()).then(|| Dec2::from(a))
}
