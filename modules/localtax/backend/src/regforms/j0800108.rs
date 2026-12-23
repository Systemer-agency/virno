//! J0800108 «Податкова декларація з рентної плати» (квартальна) з додатком 5 J0810508 «Розрахунок з
//! рентної плати за спеціальне використання води» (наказ Мінфіну від 07.09.2023 № 487): filed where
//! the payer is registered for tax (п. 257.3.4 ПКУ), with an annex for every water source, that is
//! a water body code of a permit (примітка 9 до додатка 5).

use engine::prelude::*;
use regforms::forms::{
    Dec0, Dec1, Dec2, Fixed, Int, J0800108, J0800108Required, J0810508, J0810508Required,
};
use regforms::{Check, FillRequest, Filled, FormData, FormPackage};

use engine::typed::{FieldSet, Kind, Ref};

use super::common::quarter_docs;
use crate::documents::water_rent_calc::calc::water_calc;
use crate::documents::water_rent_calc::{WaterRentCalc, WaterRentHeader};
use crate::domain::units::CubicMeters;
use crate::domain::water::WaterCoefficient;
use crate::model::catalogs::{WaterSource, WaterSourceData};
use crate::model::norms;

pub const FORM: &str = "J0800108";
pub const ANNEX_WATER: &str = "J0810508";

pub fn package() -> FormPackage {
    FormPackage::new(FORM)
        .own_calendar()
        .norm("наказ Мінфіну від 07.09.2023 № 487; ПКУ ст. 255, 257")
        .periods(&[regforms::InYear::Quarter])
        .valid_from(kernel::period!(2024, 3))
        .annex(ANNEX_WATER)
        .check(Check::new(
            "R044G3 = sum(J0810508.R013G3)",
            "Рядок 4.4 = сума рядків 13 додатків 5",
        ))
}

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<regforms::RegForms>(regforms::registry::form(package(), fill));
}

/// The codes of додаток 5 (J0810508) that the card of each water source of the quarter must have:
/// the place code by КАТОТТГ (`HKATOTTG1`) and the water body code by додаток 16 (`R06G3S`), both
/// required XSD elements (наказ Мінфіну від 07.09.2023 № 487). Without them the annex is refused
/// before the XML is built (1001 with the card's field) rather than filed invalid.
fn missing_codes(ctx: &ReadCtx<'_>, req: &FillRequest, docs: &[Document]) -> Result<()> {
    let f = WaterSourceData::F;
    let mut errors = Vec::new();
    for source in ctx.catalog_items(WaterSource::CODE, Some(&req.org))? {
        let this = Some(Ref::<WaterSource>::new(source.id));
        let mut used = false;
        for d in docs {
            if WaterRentHeader::read_draft(&d.header)
                .strict()?
                .water_source
                == this
            {
                used = true;
                break;
            }
        }
        if !used {
            continue;
        }
        let s = source.data_draft::<WaterSourceData>().strict()?;
        if s.katottg.is_none() {
            errors.push(FieldError::new(
                format!("waterSource.{}", f.katottg.name()),
                format!(
                    "У картці водного об'єкта «{}» не вказано код АТО за КАТОТТГ (місце водного об'єкта): без нього додаток 5 до декларації з рентної плати не сформувати",
                    source.name
                ),
            ));
        }
        if s.water_body_code
            .as_deref()
            .is_none_or(|c| c.trim().is_empty())
        {
            errors.push(FieldError::new(
                format!("waterSource.{}", f.water_body_code.name()),
                format!(
                    "У картці водного об'єкта «{}» не вказано код водного об'єкта (за додатком 16 до декларації): без нього додаток 5 до декларації з рентної плати не сформувати",
                    source.name
                ),
            ));
        }
    }
    Error::check(errors)
}

fn fill(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    let to = req.period.last_day();
    let from = Period::of(to).quarter_start().first_day();
    let docs = quarter_docs::<WaterRentCalc>(ctx, &req.org, from, to)?;
    missing_codes(ctx, req, &docs)?;
    let mut annexes = Vec::new();
    let mut total = Amount::ZERO;
    for source in ctx.catalog_items(WaterSource::CODE, Some(&req.org))? {
        let this = Some(Ref::<WaterSource>::new(source.id));
        let Some(doc) = docs
            .iter()
            // saturate(input): `fill` reads a form, a card or a draft before it is saved; the
            // generic check on save reports a malformed field
            .rfind(|d| WaterRentHeader::read_draft(&d.header).value.water_source == this)
        else {
            continue;
        };
        let h = WaterRentHeader::read_draft(&doc.header).strict()?;
        let s = source.data_draft::<WaterSourceData>().strict()?;
        let num = super::common::next_annex_number(&annexes)?;
        // `missing_codes` refused a card without them above
        let (Some(ato), Some(code)) = (
            s.katottg,
            s.water_body_code
                .as_deref()
                .map(str::trim)
                .filter(|c| !c.is_empty()),
        ) else {
            return Err(Error::internal("коди водного об'єкта не перевірено"));
        };
        let mut a = J0810508::new(J0810508Required {
            HNY: Int::from(req.sequence),
            HNUM: Int::from(num),
            HKATOTTG1: ato.as_str().to_string(),
            R06G3S: code.to_string(),
        });
        if !req.taxpayer.katottg.is_empty() {
            a.HKATOTTG = Some(req.taxpayer.katottg.clone());
        }
        // A blank card text is not written.
        let text = |v: &Option<String>| {
            v.as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
        };
        a.R04G2S = text(&s.permit_issuer);
        a.R04G3S = text(&s.permit_number);
        a.R041G3D = s.permit_date;
        a.R042G3 = s.permit_years.map(Int::from);
        // A blank over-limit volume (a document field) counts as none.
        // saturate: a blank volume over the limit counts as none
        let over = h.over_limit.unwrap_or_default();
        let calc = water_calc(ctx, doc)?;
        let limit = calc.as_ref().and_then(|c| c.limit);
        // The volumes of the form are DGdecimal3 (м³ to the litre), as the document keeps them.
        let volume = |v: Decimal| {
            Fixed::<3>::exact(v).ok_or_else(|| {
                Error::business(format!(
                    "Обсяг води {v} м³ має більше 3 знаків після коми: додаток 5 приймає м³ з 3 знаками"
                ))
            })
        };
        a.R07G3 = limit.map(|l| volume(l.value().decimal())).transpose()?;
        let nonzero = |v: Option<CubicMeters>| -> Result<Option<Fixed<3>>> {
            v.filter(|v| !v.is_zero())
                .map(|v| volume(v.value().decimal()))
                .transpose()
        };
        a.R08G3 = nonzero(h.cumulative_volume)?;
        a.R081G3 = nonzero(h.within_limit)?;
        a.R082G3 = nonzero(h.over_limit)?;
        // The form's rate is DGdecimal2: грн за V м³, to the kopeck.
        a.R09G3 = h
            .rate
            .map(|rate| Dec2::from(Amount::new(rate.value().decimal())));
        if let Some(c) = &calc {
            // р. 10.1–10.3: один коефіцієнт (п. 255.6, 255.7, пп. 255.11.10 ПКУ)
            match c.pricing.coefficient {
                Some((WaterCoefficient::Thermal, k)) => {
                    a.R0101G3 = Some(Fixed::<3>::round(k.decimal()));
                }
                Some((WaterCoefficient::Housing, k)) => {
                    a.R0102G3 = Some(Dec1::exact(k.decimal()).ok_or_else(|| {
                        Error::business(format!(
                            "Коефіцієнт житлово-комунальних підприємств {} має більше одного знака після коми: виправте норму законодавства",
                            k.decimal()
                        ))
                    })?);
                }
                Some((WaterCoefficient::NoMeter, k)) => {
                    a.R0103G3 = Some(Dec0::exact(k.decimal()).ok_or_else(|| {
                        Error::business(format!(
                            "Кратність рентної плати без засобів вимірювальної техніки {} — не ціле число: виправте норму законодавства",
                            k.decimal()
                        ))
                    })?);
                }
                None => {}
            }
        }
        if !over.is_zero() {
            // р. 10.4: п'ятикратний розмір понад ліміт (пп. 255.11.13 ПКУ)
            let mult = norms::WATER_OVERLIMIT_MULT.get(ctx, doc.date)?;
            a.R0104G3 = Some(Dec0::exact(mult.decimal()).ok_or_else(|| {
                Error::business(format!(
                    "Кратність рентної плати понад ліміт {} — не ціле число: виправте норму законодавства",
                    mult.decimal()
                ))
            })?);
        }
        // In р. 11, V is the unit of the rate (примітка 16 до додатка 5: 100; 1 for beverages;
        // 10 000 for fish farming).
        a.R011G2 = calc.as_ref().map(|c| Dec0::from(c.pricing.divisor));
        // The document's amounts: a blank one is 0, and 0 is not written.
        // saturate: a blank amount is left empty in the return
        let quarter = h.amount.unwrap_or_default();
        // saturate: a blank amount is left empty in the return
        a.R011G3 = nonzero_amount(h.cumulative_amount.unwrap_or_default());
        // saturate: a blank amount is left empty in the return
        a.R012G3 = nonzero_amount(h.previous_amount.unwrap_or_default());
        a.R013G3 = nonzero_amount(quarter);
        total += quarter;
        annexes.push(FormData::from(a).with_doc_count(num));
    }
    if annexes.is_empty() {
        // No special water use in the quarter: the declaration is not filed for it.
        return Err(Error::field(
            "period",
            format!(
                "Немає проведених розрахунків рентної плати за воду за {}: спершу проведіть «Розрахунок рентної плати за воду»",
                req.period.label()
            ),
        ));
    }
    let mut main = J0800108::new(J0800108Required {
        HNUM: Int::from(req.sequence),
    });
    main.R04G3 = nonzero_amount(total);
    main.R044G3 = nonzero_amount(total);
    main.R05G5 = Some(Int::from(annexes.len()));
    let mut filled = Filled::new(main);
    for a in annexes {
        filled = filled.annex(a);
    }
    Ok(filled)
}

/// An amount of the form: a zero is not written (as in `common::nonzero`).
fn nonzero_amount(a: Amount) -> Option<Dec2> {
    (!a.is_zero()).then(|| Dec2::from(a))
}
