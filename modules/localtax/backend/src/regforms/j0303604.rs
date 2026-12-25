//! J0303604 «Податкова декларація з транспортного податку» (наказ Мінфіну від 10.04.2015 № 415 у
//! ред. наказу від 30.11.2022 № 401, зі змінами наказу № 527): filed where the cars are registered,
//! separately for every territorial community (примітка 8).
//!
//! A new version of the form came with наказ Мінфіну від 12.06.2026 № 313 (ОВУ від 21.07.2026):
//! from the return for 2027 (п. 46.6 ПКУ) it is due on the new form, but the ДПС has not published
//! its XSD, so the file is still J0303604, with a warning.

use crate::model::norms::PROPERTY_TRANSPORT_DECLARATION_DEADLINE;
use chrono::{Datelike, NaiveDate};
use engine::prelude::*;
use regforms::Term;
use regforms::{Check, DocState, FillRequest, Filled, FormPackage, TaxPeriodKind};

use regforms::forms::{J0303604, J0303604Required};

use super::common::{
    self, ClarifyColumn, ClarifyYears, NEW_BLANK_XSD_CHECKED, ObjectPart, SelfCorrectionFine,
    clarify, community_of, date_param, month_of, to_office_of,
};
use crate::queries::calendar::quarter_advance_dues;
use crate::queries::transport::transport_rows;
use crate::reports::localtax_transport_calc::TRANSPORT;

pub const FORM: &str = "J0303604";

pub fn package() -> FormPackage {
    FormPackage::new(FORM).own_calendar()
        .norm("наказ Мінфіну від 10.04.2015 № 415 у ред. наказу від 30.11.2022 № 401, зі змінами наказу № 527; ПКУ ст. 267")
        .from_year_start(&[TaxPeriodKind::Year], regforms::PreStart::Include /* the tax is of the objects (land, cars, real estate) for the whole year, not of the turnovers of the books */)
        .valid_from(kernel::period!(2024, 12))
        // The form of наказ № 313 (from the year 2027) has no XSD.
        .pending_edition(regforms::PendingEdition {
            act: "наказ Мінфіну від 12.06.2026 № 313 (Офіційний вісник України від 21.07.2026)".into(),
            published: kernel::date!(2026, 7, 21),
            first_period: Period::of(kernel::date!(2027, 12, 1)),
            changes: "У новому бланку розділ I має графи податкової пільги (11–16: код і розмір пільги, сума пільги, дати початку й закінчення користування, сума пільги, використана за цільовим призначенням), а суми до сплати перенесено в графи 17–21 (річна сума = графа 10 − графа 13); у J0303604 граф пільги немає, суми стоять у графах 10–14.".into(),
            checked: NEW_BLANK_XSD_CHECKED.into(),
        })
        // Due «щороку до 20 лютого» (пп. 267.6.4 ПКУ): the norm
        // `localtax.property_transport_declaration_deadline`.
        .deadline(
            &[TaxPeriodKind::Year],
            Term::DayOfYearInForce(PROPERTY_TRANSPORT_DECLARATION_DEADLINE),
            "",
        )
        .keyed_by(&["community"])
        .param(common::community_param())
        .param(common::date_params()[0].clone())
        .param(common::date_params()[1].clone())
        .source(TRANSPORT, json!({}))
        .check(Check::new(
            "R002G10 = sum(T1RXXXXG10)",
            "Рядок 2: графа 10 = сума рядків",
        ))
        .check(Check::new(
            "R002G10 = R002G11 + R002G12 + R002G13 + R002G14",
            "Рядок 2: графа 10 = сума граф 11–14",
        ))
}

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<regforms::RegForms>(regforms::registry::form(package(), fill));
}

fn fill(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    let mut errors = Vec::new();
    let community = community_of(ctx, req, &mut errors)?;
    let from = date_param(req, "from", &mut errors);
    let changes = date_param(req, "changesFrom", &mut errors);
    Error::check(errors)?;
    let Some(community) = community else {
        return Err(Error::internal("громаду не прочитано"));
    };
    let year = req.period.year_of().get();
    let (cars, notices) = transport_rows(ctx, &req.org, req.period.year_of(), Some(community.id))?;
    // A year before 2015: no transport tax, no declaration.
    if let Some(notice) = notices.into_iter().next() {
        return Err(Error::business(notice.message()));
    }
    if cars.is_empty() {
        return Err(Error::business(format!(
            "У громаді «{}» немає легкових автомобілів організації з переліку Мінекономіки, що оподатковуються у {year} році: декларацію не подають",
            community.name
        )));
    }
    let mut f = J0303604::new(J0303604Required {
        HNY: req.sequence.into(),
    });
    // Resident (примітка до форми: HJ is a resident legal entity, HNR a non-resident).
    f.HJ = true;
    f.HKATOTTG = Some(community.katottg.as_str().to_string());
    let mut totals = [Amount::ZERO; 5];
    // The table rows are numbered from 1.
    for (r, y) in (1u32..).zip(&cars) {
        let c = &y.car;
        f.T1RXXXXG2S.set(r, c.vin.as_str());
        f.T1RXXXXG3S.set(r, c.brand.as_str());
        f.T1RXXXXG4S.set(r, c.model.as_str());
        f.T1RXXXXG5D.set(
            r,
            format!("{:02}{}", c.manufactured.month(), c.manufactured.year()),
        );
        if let Some(code) = c.fuel_code() {
            f.T1RXXXXG6.set(r, code);
        }
        if let Some(cc) = c.engine_cc {
            f.T1RXXXXG7.set(r, cc);
        }
        // In графа 8: the date of registration (or re-registration); after deregistration, the date
        // of deregistration.
        let date8 = c
            .deregistered_on
            .filter(|t| t.year() == year)
            // saturate: a vehicle not deregistered in the year: the date of its registration (the comment above)
            .unwrap_or(c.registered_on);
        f.T1RXXXXG8D.set(r, date8);
        let months: u32 = y.quarter_months.iter().sum();
        f.T1RXXXXG9.set(r, months);
        if !y.annual.is_zero() {
            f.T1RXXXXG10.set(r, y.annual);
        }
        totals[0] += y.annual;
        let quarter_cols = [
            &mut f.T1RXXXXG11,
            &mut f.T1RXXXXG12,
            &mut f.T1RXXXXG13,
            &mut f.T1RXXXXG14,
        ];
        for (q, col) in quarter_cols.into_iter().enumerate() {
            if !y.quarters[q].is_zero() {
                col.set(r, y.quarters[q]);
            }
            totals[q + 1] += y.quarters[q];
        }
    }
    f.R002G2 = Some(year.into());
    let nonzero = |a: Amount| (!a.is_zero()).then(|| a.into());
    f.R002G10 = nonzero(totals[0]);
    f.R002G11 = nonzero(totals[1]);
    f.R002G12 = nonzero(totals[2]);
    f.R002G13 = nonzero(totals[3]);
    f.R002G14 = nonzero(totals[4]);
    // The month of «придбано протягом року — починаючи з».
    let from = from.or_else(|| {
        let dates: Vec<NaiveDate> = cars.iter().map(|y| y.car.registered_on).collect();
        (!dates.iter().any(|d| d.year() < year))
            .then(|| dates.into_iter().min())
            .flatten()
    });
    f.HMONTH2 = month_of(from);
    // The «з урахуванням уточнень з» of a clarifying return, if left empty, takes the month in
    // which a car was registered after the filed return (ЗІР 110.05 № 40617). A sale is not taken:
    // for it ЗІР 110.01 № 41437 names the month before the month of the sale, and the accountant
    // enters it.
    let changes = changes
        .or_else(|| common::changes_after_filed(req, cars.iter().map(|y| y.car.registered_on)));
    f.HMONTH1 = month_of(changes);
    if req.state == DocState::Clarifying
        && let Some(filing) = req.previous.as_ref()
        && let Some(prev) = filing.form(FORM)
    {
        // The form has no line «у зв'язку зі зміною об'єкта», and п. 50.4 ПКУ does not name the
        // transport tax. So the п. 50.1 fine is «від такої суми» of the underpayment: the whole
        // increase of a quarter whose advance (пп. 267.8.1 «б» ПКУ) was due before the
        // clarification, and nothing for a quarter not due yet. There is no underpayment there,
        // whether the increase corrects an error or adds a car bought during the year (ЗІР 110.01
        // № 41437: «лише за періоди, за якими на момент подання Декларації минув термін сплати»). A
        // car declared after its quarter's deadline is fined with the quarter (the cautious
        // reading).
        let cal = engine::calendar::NormCalendar::load(ctx)?;
        let dues = quarter_advance_dues(ctx, &cal, req.period.year_of())?;
        // The columns 10–14 of рядок 2 (графа 10 has no fine).
        let columns = vec![
            ClarifyColumn {
                current: f.R002G10,
                filed: J0303604::R002G10,
                previous: &mut f.R003G10,
                increase: &mut f.R004G10,
                split: None,
                decrease: &mut f.R005G10,
                fine: None,
                object: ObjectPart::SumOfColumns,
                due: None,
            },
            ClarifyColumn {
                current: f.R002G11,
                filed: J0303604::R002G11,
                previous: &mut f.R003G11,
                increase: &mut f.R004G11,
                split: None,
                decrease: &mut f.R005G11,
                fine: Some(&mut f.R006G11),
                object: ObjectPart::Nothing,
                due: dues[0],
            },
            ClarifyColumn {
                current: f.R002G12,
                filed: J0303604::R002G12,
                previous: &mut f.R003G12,
                increase: &mut f.R004G12,
                split: None,
                decrease: &mut f.R005G12,
                fine: Some(&mut f.R006G12),
                object: ObjectPart::Nothing,
                due: dues[1],
            },
            ClarifyColumn {
                current: f.R002G13,
                filed: J0303604::R002G13,
                previous: &mut f.R003G13,
                increase: &mut f.R004G13,
                split: None,
                decrease: &mut f.R005G13,
                fine: Some(&mut f.R006G13),
                object: ObjectPart::Nothing,
                due: dues[2],
            },
            ClarifyColumn {
                current: f.R002G14,
                filed: J0303604::R002G14,
                previous: &mut f.R003G14,
                increase: &mut f.R004G14,
                split: None,
                decrease: &mut f.R005G14,
                fine: Some(&mut f.R006G14),
                object: ObjectPart::Nothing,
                due: dues[3],
            },
        ];
        let years = ClarifyYears {
            previous: Some(&mut f.R003G2),
            increase: Some(&mut f.R004G2),
            increase_other: None,
            decrease: Some(&mut f.R005G2),
        };
        let fine = SelfCorrectionFine::of(ctx, req.state, req.today)?;
        clarify(columns, years, prev, &fine, year)?;
    }
    Ok(to_office_of(ctx, &community, Filled::new(f)))
}
