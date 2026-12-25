//! J0602008 «Податкова декларація з плати за землю» (наказ Мінфіну від 16.06.2015 № 560 у ред.
//! наказу від 18.02.2022 № 83, зі змінами наказу від 26.09.2023 № 520): a separate return for every
//! territorial community and kind of payment, «Земельний податок» (розділ I) or «Орендна плата»
//! (розділ II); примітка 1 до форми.

use crate::model::norms::ANNUAL_DECLARATION_DEADLINE;
use crate::rules::notices::LocaltaxNotice;
use chrono::{Datelike, NaiveDate};
use engine::notice::Notice;
use engine::prelude::*;
use regforms::Term;
use regforms::forms::{Dec2, Int, J0602008, J0602008Required};
use regforms::{Check, DocState, FillRequest, Filled, FormPackage, TaxPeriodKind};

use super::common::{
    self, ClarifyColumn, ClarifyYears, ObjectPart, SelfCorrectionFine, clarify, community_of,
    date_param, day_of, fixed, month_of, nonzero, put_amount, to_office_of,
};
use crate::domain::land::{NgoSource, PlotYear};
use crate::domain::units::{Hectares, SquareMeters};
use crate::model::norms::percent_text;
use crate::model::objects::{LandKind, land_tax_rate_for};
use crate::queries::calendar::land_payment_dues;
use crate::queries::land::{land_months_as_filed, land_rows};
use crate::reports::localtax_land_calc::LAND;

pub const FORM: &str = "J0602008";

pub fn package() -> FormPackage {
    FormPackage::new(FORM).own_calendar()
        .norm("наказ Мінфіну від 16.06.2015 № 560 у ред. наказу від 18.02.2022 № 83, зі змінами наказу від 26.09.2023 № 520; ПКУ ст. 269–289")
        .from_year_start(&[TaxPeriodKind::Year], regforms::PreStart::Include /* the tax is of the objects (land, cars, real estate) for the whole year, not of the turnovers of the books */)
        .valid_from(kernel::period!(2024, 12))
        // Due «щороку до 20 лютого поточного року» (п. 286.2 ПКУ): the norm
        // `localtax.annual_declaration_deadline`.
        .deadline(
            &[TaxPeriodKind::Year],
            Term::DayOfYear(ANNUAL_DECLARATION_DEADLINE),
            "",
        )
        .keyed_by(&["community", "kind"])
        .param(common::community_param())
        .param(
            FieldMeta::enumeration(
                "kind",
                "Вид плати",
                &[("LAND_TAX", "Земельний податок"), ("LAND_RENT", "Орендна плата")],
            )
            .required(),
        )
        .param(common::date_params()[0].clone())
        .param(common::date_params()[1].clone())
        .source(LAND, json!({}))
        .check(Check::new(
            "R01G23 = sum(T1RXXXXG23)",
            "Рядок 2 розділу I: к. 23 = сума рядків",
        ))
        .check(Check::new(
            "R02G18 = sum(T2RXXXXG18)",
            "Рядок 2 розділу II: к. 18 = сума рядків",
        ))
        .check(Check::new(
            "R03G3 = R01G23 + R02G18",
            "к. 3 р. 3 розділу III = к. 23 р. 2 розділу I або к. 18 р. 2 розділу II (примітка 24)",
        ))
        .check(Check::new(
            "R03G3 = R03G4 + R03G5 + R03G6 + R03G7 + R03G8 + R03G9 + R03G10 + R03G11 + R03G12 + R03G13 + R03G14 + R03G15",
            "Річна сума розділу III = сума за місяцями",
        ))
}

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<regforms::RegForms>(regforms::registry::form(package(), fill));
}

fn fill(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    let mut errors = Vec::new();
    let community = community_of(ctx, req, &mut errors)?;
    let kind = match req.params.get("kind").and_then(Value::as_str) {
        Some(k) => match LandKind::parse(k) {
            Some(k) => Some(k),
            None => {
                errors.push(FieldError::new(
                    "params.kind",
                    "Вид плати — «LAND_TAX» (земельний податок) або «LAND_RENT» (орендна плата)",
                ));
                None
            }
        },
        None => {
            errors.push(FieldError::new(
                "params.kind",
                "Оберіть вид плати: земельний податок або орендна плата — на кожен подається окрема декларація (примітка 1 до форми)",
            ));
            None
        }
    };
    let from = date_param(req, "from", &mut errors);
    let changes = date_param(req, "changesFrom", &mut errors);
    Error::check(errors)?;
    let (Some(community), Some(kind)) = (community, kind) else {
        return Err(Error::internal("громаду не прочитано"));
    };
    let year = req.period.year_of().get();
    let (plots, problems) = land_rows(
        ctx,
        &req.org,
        req.period.year_of(),
        Some(community.id),
        Some(kind),
    )?;
    if plots.is_empty() && problems.is_empty() {
        return Err(Error::business(format!(
            "У громаді «{}» немає земельних ділянок організації, за якими у {year} році сплачується {}: декларацію за цією громадою не подають",
            community.name,
            match kind {
                LandKind::Tax => "земельний податок",
                LandKind::Rent => "орендна плата",
            }
        )));
    }
    let mut f = J0602008::new(J0602008Required {
        HNY: req.sequence.into(),
    });
    match kind {
        LandKind::Tax => f.HPZ = true,
        LandKind::Rent => f.HPO = true,
    }
    f.HKATOTTG = Some(community.katottg.as_str().to_string());
    // The «починаючи з» date is that of the new plot or contract. Without it, if every plot of the
    // community arose during the year, it is the earliest of their dates.
    let from = from.or_else(|| new_during_year(&plots, year));
    // «з урахуванням уточнень з» of a clarifying declaration left empty: the day a plot arose or
    // ended after the filed declaration (ЗІР 111.05 № 39880)
    let changes = changes.or_else(|| {
        common::changes_after_filed(
            req,
            plots.iter().flat_map(|y| {
                std::iter::once(y.plot.right_date)
                    .chain(y.plot.right_end)
                    .chain(y.plot.lease_end)
            }),
        )
    });
    f.HDAY2 = day_of(from);
    f.HMONTH2 = month_of(from);
    f.HDAY1 = day_of(changes);
    f.HMONTH1 = month_of(changes);
    let mut row = 0u32;
    let (mut ha, mut sqm) = (Hectares::ZERO, SquareMeters::ZERO);
    let (mut annual, mut relief, mut to_pay) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
    let mut months = [Amount::ZERO; 12];
    for y in &plots {
        let p = &y.plot;
        // saturate: a plot without an area adds none
        ha += p.area.ha.unwrap_or_default();
        // saturate: a plot without an area adds none
        sqm += p.area.sqm.unwrap_or_default();
        for (i, m) in y.months.iter().enumerate() {
            months[i] += *m;
        }
        for line in &y.lines {
            row += 1;
            // The normative monetary value of a unit, hryvnias with kopecks (к. 14 / к. 15 of
            // розділ I, к. 15 / к. 16 of розділ II).
            let ngo = Dec2::exact(y.ngo.per_unit.decimal()).ok_or_else(|| {
                Error::business(format!(
                    "Нормативна грошова оцінка {} ділянки «{}» має більше двох знаків після коми",
                    y.ngo.per_unit.decimal(),
                    p.name
                ))
            })?;
            let (unit_ngo, arable_ngo) = if y.ngo.source == NgoSource::Arable {
                (None, Some(ngo))
            } else {
                (Some(ngo), None)
            };
            let partial = if line.partial.is_zero() {
                None
            } else {
                Some(fixed::<4>(
                    line.partial.decimal(),
                    "Частка неповних місяців",
                )?)
            };
            let full = (line.full > 0).then_some(line.full);
            let ha_cell = match p.area.ha {
                Some(a) => Some(fixed::<4>(a.value().decimal(), "Площа ділянки, га")?),
                None => None,
            };
            let rate = fixed::<4>(line.rate.value(), "Ставка плати за землю")?;
            match kind {
                LandKind::Tax => {
                    f.T1RXXXXG2S.set(row, p.purpose.as_str());
                    f.T1RXXXXG3.set(row, p.right.form_code());
                    if !p.right_doc_number.is_empty() {
                        f.T1RXXXXG4S.set(row, p.right_doc_number.as_str());
                    }
                    f.T1RXXXXG5D.set(row, p.right_date);
                    if !p.right_reg_number.is_empty() {
                        f.T1RXXXXG6S.set(row, p.right_reg_number.as_str());
                    }
                    if let Some(s) = partial {
                        f.T1RXXXXG7.set(row, s);
                    }
                    if let Some(n) = full {
                        f.T1RXXXXG8.set(row, n);
                    }
                    if !p.cadastral.is_empty() {
                        f.T1RXXXXG9S.set(row, p.cadastral.as_str());
                    }
                    if let Some(k) = &p.katottg {
                        f.T1RXXXXG10S.set(row, k.as_str());
                    }
                    if !p.address.is_empty() {
                        f.T1RXXXXG11S.set(row, p.address.as_str());
                    }
                    if let Some(a) = ha_cell {
                        f.T1RXXXXG12.set(row, a);
                    } else if let Some(a) = p.area.sqm {
                        f.T1RXXXXG13.set(row, square_meters(a)?);
                    }
                    if let Some(n) = unit_ngo {
                        f.T1RXXXXG14.set(row, n);
                    }
                    if let Some(n) = arable_ngo {
                        f.T1RXXXXG15.set(row, n);
                    }
                    f.T1RXXXXG16.set(row, rate);
                    put_amount(&mut f.T1RXXXXG17, row, line.annual);
                    if let Some(r) = &line.relief {
                        if !r.code.is_empty() {
                            f.T1RXXXXG18.set(row, Int::code(r.code.as_str()));
                        }
                        f.T1RXXXXG19
                            .set(row, fixed::<2>(r.percent.value(), "Розмір пільги, %")?);
                        f.T1RXXXXG20D.set(row, r.from);
                        f.T1RXXXXG21D.set(row, r.to);
                        put_amount(&mut f.T1RXXXXG22, row, r.amount);
                        relief += r.amount;
                    }
                    put_amount(&mut f.T1RXXXXG23, row, line.to_pay);
                }
                LandKind::Rent => {
                    f.T2RXXXXG2S.set(row, p.purpose.as_str());
                    if let Some(dt) = p.lease_contract_date {
                        f.T2RXXXXG3D.set(row, dt);
                    }
                    if !p.lease_contract_number.is_empty() {
                        f.T2RXXXXG4S.set(row, p.lease_contract_number.as_str());
                    }
                    f.T2RXXXXG5D.set(row, p.right_date);
                    if !p.right_reg_number.is_empty() {
                        f.T2RXXXXG6S.set(row, p.right_reg_number.as_str());
                    }
                    if let Some(e) = p.lease_end {
                        f.T2RXXXXG7D.set(row, e);
                    }
                    if let Some(s) = partial {
                        f.T2RXXXXG8.set(row, s);
                    }
                    if let Some(n) = full {
                        f.T2RXXXXG9.set(row, n);
                    }
                    if !p.cadastral.is_empty() {
                        f.T2RXXXXG10S.set(row, p.cadastral.as_str());
                    }
                    if let Some(k) = &p.katottg {
                        f.T2RXXXXG11S.set(row, k.as_str());
                    }
                    if !p.address.is_empty() {
                        f.T2RXXXXG12S.set(row, p.address.as_str());
                    }
                    if let Some(a) = ha_cell {
                        f.T2RXXXXG13.set(row, a);
                    } else if let Some(a) = p.area.sqm {
                        f.T2RXXXXG14.set(row, square_meters(a)?);
                    }
                    if let Some(n) = unit_ngo {
                        f.T2RXXXXG15.set(row, n);
                    }
                    if let Some(n) = arable_ngo {
                        f.T2RXXXXG16.set(row, n);
                    }
                    f.T2RXXXXG17.set(row, rate);
                    put_amount(&mut f.T2RXXXXG18, row, line.annual);
                }
            }
            annual += line.annual;
            to_pay += line.to_pay;
        }
    }
    let ha_total = if ha.is_zero() {
        None
    } else {
        Some(fixed::<4>(ha.value().decimal(), "Площа ділянок, га")?)
    };
    let sqm_total = if sqm.is_zero() {
        None
    } else {
        Some(square_meters(sqm)?)
    };
    match kind {
        LandKind::Tax => {
            (f.R01G12, f.R01G13) = (ha_total, sqm_total);
            f.R01G17 = nonzero(annual);
            f.R01G22 = nonzero(relief);
            f.R01G23 = nonzero(to_pay);
        }
        LandKind::Rent => {
            (f.R02G13, f.R02G14) = (ha_total, sqm_total);
            f.R02G18 = nonzero(annual);
        }
    }
    // In розділ III: the annual sum and the monthly ones (к. 4 is January … к. 15 December).
    let total = months.iter().fold(Amount::ZERO, |a, m| a + *m);
    f.R03G3 = nonzero(total);
    for (cell, m) in [
        &mut f.R03G4,
        &mut f.R03G5,
        &mut f.R03G6,
        &mut f.R03G7,
        &mut f.R03G8,
        &mut f.R03G9,
        &mut f.R03G10,
        &mut f.R03G11,
        &mut f.R03G12,
        &mut f.R03G13,
        &mut f.R03G14,
        &mut f.R03G15,
    ]
    .into_iter()
    .zip(months)
    {
        *cell = nonzero(m);
    }
    if req.state == DocState::Clarifying
        && let Some(filing) = req.previous.as_ref()
        && let Some(prev) = filing.form(FORM)
    {
        // The months as the plots stood when the return was filed: the increase above them is the
        // change of the objects (рядок 5.1, п. 50.4 ПКУ); the rest corrects an error (рядок 5.2,
        // with the fine of п. 50.1).
        let as_filed = land_months_as_filed(
            ctx,
            &req.org,
            req.period.year_of(),
            community.id,
            kind,
            filing.d_fill,
        )?;
        let month = |i: usize| ObjectPart::AsFiled(as_filed[i]);
        // The payment deadlines of the months (п. 287.3 ПКУ): the fine of п. 50.1 applies only to
        // the months whose deadline passed before the clarification.
        let cal = engine::calendar::NormCalendar::load(ctx)?;
        let dues = land_payment_dues(ctx, &cal, req.period.year_of())?;
        // The columns 3–15 of розділ III: the year and the months.
        let columns = vec![
            ClarifyColumn {
                current: f.R03G3,
                filed: J0602008::R03G3,
                previous: &mut f.R04G3,
                increase: &mut f.R05G3,
                split: Some([&mut f.R051G3, &mut f.R052G3]),
                decrease: &mut f.R06G3,
                fine: Some(&mut f.R07G3),
                object: ObjectPart::SumOfColumns,
                due: None,
            },
            ClarifyColumn {
                current: f.R03G4,
                filed: J0602008::R03G4,
                previous: &mut f.R04G4,
                increase: &mut f.R05G4,
                split: Some([&mut f.R051G4, &mut f.R052G4]),
                decrease: &mut f.R06G4,
                fine: Some(&mut f.R07G4),
                object: month(0),
                due: Some(dues[0]),
            },
            ClarifyColumn {
                current: f.R03G5,
                filed: J0602008::R03G5,
                previous: &mut f.R04G5,
                increase: &mut f.R05G5,
                split: Some([&mut f.R051G5, &mut f.R052G5]),
                decrease: &mut f.R06G5,
                fine: Some(&mut f.R07G5),
                object: month(1),
                due: Some(dues[1]),
            },
            ClarifyColumn {
                current: f.R03G6,
                filed: J0602008::R03G6,
                previous: &mut f.R04G6,
                increase: &mut f.R05G6,
                split: Some([&mut f.R051G6, &mut f.R052G6]),
                decrease: &mut f.R06G6,
                fine: Some(&mut f.R07G6),
                object: month(2),
                due: Some(dues[2]),
            },
            ClarifyColumn {
                current: f.R03G7,
                filed: J0602008::R03G7,
                previous: &mut f.R04G7,
                increase: &mut f.R05G7,
                split: Some([&mut f.R051G7, &mut f.R052G7]),
                decrease: &mut f.R06G7,
                fine: Some(&mut f.R07G7),
                object: month(3),
                due: Some(dues[3]),
            },
            ClarifyColumn {
                current: f.R03G8,
                filed: J0602008::R03G8,
                previous: &mut f.R04G8,
                increase: &mut f.R05G8,
                split: Some([&mut f.R051G8, &mut f.R052G8]),
                decrease: &mut f.R06G8,
                fine: Some(&mut f.R07G8),
                object: month(4),
                due: Some(dues[4]),
            },
            ClarifyColumn {
                current: f.R03G9,
                filed: J0602008::R03G9,
                previous: &mut f.R04G9,
                increase: &mut f.R05G9,
                split: Some([&mut f.R051G9, &mut f.R052G9]),
                decrease: &mut f.R06G9,
                fine: Some(&mut f.R07G9),
                object: month(5),
                due: Some(dues[5]),
            },
            ClarifyColumn {
                current: f.R03G10,
                filed: J0602008::R03G10,
                previous: &mut f.R04G10,
                increase: &mut f.R05G10,
                split: Some([&mut f.R051G10, &mut f.R052G10]),
                decrease: &mut f.R06G10,
                fine: Some(&mut f.R07G10),
                object: month(6),
                due: Some(dues[6]),
            },
            ClarifyColumn {
                current: f.R03G11,
                filed: J0602008::R03G11,
                previous: &mut f.R04G11,
                increase: &mut f.R05G11,
                split: Some([&mut f.R051G11, &mut f.R052G11]),
                decrease: &mut f.R06G11,
                fine: Some(&mut f.R07G11),
                object: month(7),
                due: Some(dues[7]),
            },
            ClarifyColumn {
                current: f.R03G12,
                filed: J0602008::R03G12,
                previous: &mut f.R04G12,
                increase: &mut f.R05G12,
                split: Some([&mut f.R051G12, &mut f.R052G12]),
                decrease: &mut f.R06G12,
                fine: Some(&mut f.R07G12),
                object: month(8),
                due: Some(dues[8]),
            },
            ClarifyColumn {
                current: f.R03G13,
                filed: J0602008::R03G13,
                previous: &mut f.R04G13,
                increase: &mut f.R05G13,
                split: Some([&mut f.R051G13, &mut f.R052G13]),
                decrease: &mut f.R06G13,
                fine: Some(&mut f.R07G13),
                object: month(9),
                due: Some(dues[9]),
            },
            ClarifyColumn {
                current: f.R03G14,
                filed: J0602008::R03G14,
                previous: &mut f.R04G14,
                increase: &mut f.R05G14,
                split: Some([&mut f.R051G14, &mut f.R052G14]),
                decrease: &mut f.R06G14,
                fine: Some(&mut f.R07G14),
                object: month(10),
                due: Some(dues[10]),
            },
            ClarifyColumn {
                current: f.R03G15,
                filed: J0602008::R03G15,
                previous: &mut f.R04G15,
                increase: &mut f.R05G15,
                split: Some([&mut f.R051G15, &mut f.R052G15]),
                decrease: &mut f.R06G15,
                fine: Some(&mut f.R07G15),
                object: month(11),
                due: Some(dues[11]),
            },
        ];
        let years = ClarifyYears {
            previous: Some(&mut f.R04G2),
            increase: Some(&mut f.R05G2),
            increase_other: Some(&mut f.R052G2),
            decrease: None,
        };
        let fine = SelfCorrectionFine::of(ctx, req.state, req.today)?;
        clarify(columns, years, prev, &fine, year)?;
    }
    let mut filled = to_office_of(ctx, &community, Filled::new(f));
    for p in problems {
        filled = filled.error("community.landRates", p.message());
    }
    if let Some(n) =
        common::new_after_deadline_warning(ctx, req, &package(), "категорія 111.05, № 39880")?
    {
        filled = filled.notice(n);
    }
    for y in &plots {
        if y.plot.cadastral.is_empty() && !y.plot.right_reg_number.is_empty() {
            filled = filled.error(
                "plot.cadastralNumber",
                format!(
                    "Для зареєстрованої ділянки «{}» не вказано кадастровий номер (к. 9 розділу I, к. 10 розділу II)",
                    y.plot.name
                ),
            );
        }
        if kind == LandKind::Rent
            && let Some(rate) = y.plot.lease_rate
            && let Some(tax) = land_tax_rate_for(ctx, &y.plot, req.period.last_day())?
            && rate < tax
        {
            filled = filled.notice(Notice::new(
                LocaltaxNotice::LeaseRateBelowTax,
                format!(
                    "Орендна плата за ділянку «{}» ({} НГО) менша за земельний податок ({} НГО): за пп. 288.5.1 ПКУ вона не може бути меншою",
                    y.plot.name,
                    percent_text(rate),
                    percent_text(tax)
                ),
            ));
        }
    }
    Ok(filled)
}

/// An area in square metres (к. 13 of розділ I, к. 14 of розділ II: `DGdecimal2`).
fn square_meters(a: SquareMeters) -> Result<Dec2> {
    let v = a.value().decimal();
    Dec2::exact(v).ok_or_else(|| {
        Error::business(format!(
            "Площа {v} м² має більше двох знаків після коми: у декларації — до сотих"
        ))
    })
}

/// The earliest date on which a plot of the return arose, if all of them arose during the year.
fn new_during_year(plots: &[PlotYear], year: i32) -> Option<NaiveDate> {
    let dates: Vec<NaiveDate> = plots.iter().map(|y| y.plot.right_date).collect();
    if dates.is_empty() || dates.iter().any(|d| d.year() < year) {
        return None;
    }
    dates.into_iter().min()
}
