//! J0302108 «Податкова декларація з податку на нерухоме майно, відмінне від земельної ділянки» з
//! додатками J0312108 (житлова нерухомість) і J0312208 (нежитлова), наказ МФУ від 10.04.2015 № 408
//! у ред. наказу від 10.11.2022 № 371, зі змінами наказів № 519 і № 431. One return goes to each
//! tax office, with a separate annex for every community it serves (примітка 1 до форми, примітка 3
//! до додатків).

use crate::model::norms::PROPERTY_TRANSPORT_DECLARATION_DEADLINE;
use crate::rules::notices::LocaltaxNotice;
use chrono::{Datelike, NaiveDate};
use engine::notice::Notice;
use engine::prelude::*;
use regforms::Term;
use regforms::forms::{
    Dec2, Int, J0302108, J0302108Required, J0312108, J0312108Required, J0312208, J0312208Required,
};
use regforms::{
    Check, DocState, FillRequest, Filled, FormData, FormPackage, PreviousForm, TaxPeriodKind,
};

use super::common::{
    self, ClarifyColumn, ClarifyYears, ObjectPart, SelfCorrectionFine, clarify, community_of,
    date_param, day_of, fixed, month_text_of, nonzero, put_amount, to_office_of, whole_uah,
};
use engine::typed::{Kind, Ref};

use crate::domain::property::EstateYear;
use crate::domain::units::SquareMeters;
use crate::model::catalogs::TerritorialCommunity;
use crate::model::objects::Community;
use crate::queries::calendar::quarter_advance_dues;
use crate::queries::property::{estate_rows, estates_as_filed};
use crate::reports::localtax_property_calc::PROPERTY;

pub const FORM: &str = "J0302108";
pub const RESIDENTIAL: &str = "J0312108";
pub const NON_RESIDENTIAL: &str = "J0312208";

pub fn package() -> FormPackage {
    FormPackage::new(FORM).own_calendar()
        .norm("наказ Мінфіну від 10.04.2015 № 408 у ред. наказу від 10.11.2022 № 371, зі змінами наказів від 26.09.2023 № 519 і від 09.09.2024 № 431; ПКУ ст. 266")
        .from_year_start(&[TaxPeriodKind::Year], regforms::PreStart::Include /* the tax is of the objects (land, cars, real estate) for the whole year, not of the turnovers of the books */)
        // The amendments of № 431 of 09.09.2024 apply from the returns for 2025 (`valid_from`
        // unverified).
        .valid_from(kernel::period!(2025, 12))
        // Due «щороку до 20 лютого» (пп. 266.7.5 ПКУ): the norm
        // `localtax.property_transport_declaration_deadline`.
        .deadline(
            &[TaxPeriodKind::Year],
            Term::DayOfYearInForce(PROPERTY_TRANSPORT_DECLARATION_DEADLINE),
            "",
        )
        .annex(RESIDENTIAL)
        .annex(NON_RESIDENTIAL)
        .keyed_by(&["community"])
        .param(common::community_param())
        .param(common::date_params()[0].clone())
        .param(common::date_params()[1].clone())
        .source(PROPERTY, json!({}))
        .check(Check::new(
            "R061G3 = sum(J0312208.R03G22)",
            "Рядок 6.1 = сума графи 22 рядка 3 розділу I додатків 2",
        ))
        .check(Check::new(
            "R051G3 = sum(J0312108.R03G23)",
            "Рядок 5.1 = сума графи 23 рядка 3 розділу I додатків 1",
        ))
}

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<regforms::RegForms>(regforms::registry::form(package(), fill));
}

/// The communities served by the tax office of `community` (the same reference or code).
fn same_office(all: &[Community], community: &Community) -> Vec<Community> {
    let key = |c: &Community| c.tax_office.as_ref().map(|v| v.to_string());
    let mut out: Vec<Community> = all
        .iter()
        .filter(|c| c.id == community.id || (key(c).is_some() && key(c) == key(community)))
        .cloned()
        .collect();
    out.sort_by_cached_key(|c| (c.katottg, engine::catalog::uk_sort_key(&c.name)));
    out
}

/// The annex figures that the main form sums (рядки 5.1–5.4, 6.1–6.4), from column 3: рядок 3 (the
/// year's sum due) and the clarification lines «до збільшення» (5), «до зменшення» (6) and the fine
/// (7).
#[derive(Debug, Clone, Copy, Default)]
struct AnnexTotals {
    due: Amount,
    increase: Amount,
    decrease: Amount,
    fine: Amount,
}

impl AnnexTotals {
    fn add(&mut self, cells: [Option<Dec2>; 4]) {
        let amount = |c: Option<Dec2>| match c {
            Some(v) => Amount::new(v.decimal()),
            None => Amount::ZERO,
        };
        self.due += amount(cells[0]);
        self.increase += amount(cells[1]);
        self.decrease += amount(cells[2]);
        self.fine += amount(cells[3]);
    }
}

/// The marks of an annex clarification (the community from the previous return).
struct AnnexClarification<'a> {
    prev: &'a PreviousForm,
    /// The self-correction fine (п. 50.1 ПКУ): a share of the increase that corrects an error
    /// (рядок 5.2) in the quarters whose payment deadline has passed.
    fine: SelfCorrectionFine,
    /// The columns «рік, I–IV квартал»: the parts due to the change of the objects (рядок 5.1,
    /// п. 50.4 ПКУ) and the payment deadlines. The year column sums the quarters; a quarter is
    /// measured against the annex as its objects stood when the return was filed.
    columns: AnnexColumns,
}

/// The columns of an annex's clarification lines.
#[derive(Clone, Copy)]
struct AnnexColumns {
    year: AnnexColumn,
    q1: AnnexColumn,
    q2: AnnexColumn,
    q3: AnnexColumn,
    q4: AnnexColumn,
}

/// A column's [`ObjectPart`] and its quarter's payment deadline (`None` for the year).
#[derive(Clone, Copy)]
struct AnnexColumn {
    object: ObjectPart,
    due: Option<NaiveDate>,
}

/// Fills one community's annex, J0312108 (житлова; графа 16 is the надбавка of пп. 266.7.1-1 ПКУ,
/// and the columns after it shift by one) or J0312208 (нежитлова): the object rows, рядок 2.0
/// «Усього», рядок 3 «Нараховано на рік» and the clarification lines. The call names the fields
/// that differ between the two forms: the annual sum, the relief (code, percent, from, to, sum),
/// the sum due and quarters I–IV, each with its column of рядок 2 (and of рядок 3 for the sum due
/// and the quarters).
macro_rules! estate_annex {
    (
        $form:ident, $required:ident, $num:expr, $req:expr, $community:expr, $rows:expr,
        $clarification:expr,
        $(surcharge: ($sur:ident, $sur_total:ident),)?
        annual: ($annual:ident, $annual_total:ident),
        relief: ($code:ident, $pct:ident, $rel_from:ident, $rel_to:ident, $rel:ident, $rel_total:ident),
        due: ($due:ident, $due_total:ident, $due_year:ident),
        quarters: [$(($q:ident, $q_total:ident, $q_year:ident)),+],
        clarify: [$(($cur:ident, $prev:ident, $inc:ident, $obj:ident, $oth:ident, $dec:ident, $fine:ident, $part:ident)),+]
    ) => {{
        let req: &FillRequest = $req;
        let community: &Community = $community;
        let rows: &[&EstateYear] = $rows;
        let year = req.period.year_of().get();
        let mut f = $form::new($required {
            HNY: req.sequence.into(),
            HNUM: $num.into(),
            R03G2: year.into(),
        });
        f.HKATOTTG = Some(community.katottg.as_str().to_string());
        if req.state == DocState::Clarifying {
            f.HZYP = Some(year.into());
        }
        let mut area = SquareMeters::ZERO;
        let (mut annual, mut relief, mut due) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
        $(let _ = stringify!($sur); let mut surcharge = Amount::ZERO;)?
        let mut quarters = [Amount::ZERO; 4];
        // The table rows are numbered from 1.
        for (r, y) in (1u32..).zip(rows.iter()) {
            let e = &y.estate;
            // The card keeps the class as 4 digits of НК 018:2023 (the invariants of `RealEstate`).
            let class = e.class.parse::<u32>().map_err(|_| {
                Error::business(format!(
                    "Клас будівлі «{}» об'єкта «{}» — не 4 цифри за НК 018:2023: виправте картку об'єкта",
                    e.class, e.name
                ))
            })?;
            f.T1RXXXXG2.set(r, class);
            if let Some(k) = &e.katottg {
                f.T1RXXXXG3S.set(r, k.as_str());
            }
            if !e.address.is_empty() {
                f.T1RXXXXG4S.set(r, e.address.as_str());
            }
            if !e.registry_number.is_empty() {
                f.T1RXXXXG5S.set(r, e.registry_number.as_str());
            }
            f.T1RXXXXG6D.set(r, e.owned_from);
            if let Some(t) = e.owned_to.filter(|t| t.year() == year) {
                f.T1RXXXXG7D.set(r, t);
            }
            f.T1RXXXXG8S.set(r, e.share_text.as_str());
            f.T1RXXXXG9
                .set(r, fixed::<4>(y.area.value().decimal(), "Площа об'єкта, м²")?);
            // кількість місяців володіння за кварталами I–IV (графи 10–13)
            for (col, n) in [
                &mut f.T1RXXXXG10,
                &mut f.T1RXXXXG11,
                &mut f.T1RXXXXG12,
                &mut f.T1RXXXXG13,
            ]
            .into_iter()
            .zip(y.quarter_months)
            {
                if n > 0 {
                    col.set(r, n);
                }
            }
            f.T1RXXXXG14.set(r, fixed::<4>(y.rate.value(), "Ставка податку")?);
            f.T1RXXXXG15
                .set(r, whole_uah(y.min_wage.decimal(), "Мінімальна заробітна плата")?);
            $(
                // J0312108: к. 16 is the surcharge of 25 000 грн (пп. 266.7.1-1), к. 17 the annual
                // sum with it.
                if !y.surcharge.is_zero() {
                    f.$sur.set(r, whole_uah(y.surcharge.decimal(), "Надбавка")?);
                }
                surcharge += y.surcharge;
            )?
            put_amount(&mut f.$annual, r, y.annual);
            if let Some(rel) = &y.relief {
                if !rel.code.is_empty() {
                    f.$code.set(r, Int::code(rel.code.as_str()));
                }
                f.$pct.set(r, fixed::<2>(rel.percent.value(), "Розмір пільги, %")?);
                f.$rel_from.set(r, rel.from);
                f.$rel_to.set(r, rel.to);
                put_amount(&mut f.$rel, r, rel.amount);
                relief += rel.amount;
            }
            put_amount(&mut f.$due, r, y.due);
            for (col, (sum, v)) in [$(&mut f.$q),+]
                .into_iter()
                .zip(quarters.iter_mut().zip(y.quarters))
            {
                put_amount(col, r, v);
                *sum += v;
            }
            area += y.area;
            annual += y.annual;
            due += y.due;
        }
        // рядок 2.0 «Усього» і рядок 3 «Нараховано на рік» the area of the declarant to the
        // hundredth of a м² (DGdecimal2)
        f.R02G9 = Some(Dec2::from(Amount::new(area.value().decimal())));
        $(
            if !surcharge.is_zero() {
                f.$sur_total = Some(whole_uah(surcharge.decimal(), "Надбавка")?);
            }
        )?
        f.$annual_total = nonzero(annual);
        f.$rel_total = nonzero(relief);
        f.$due_total = nonzero(due);
        f.$due_year = nonzero(due);
        for ((total, in_year), v) in [$((&mut f.$q_total, &mut f.$q_year)),+]
            .into_iter()
            .zip(quarters)
        {
            *total = nonzero(v);
            *in_year = nonzero(v);
        }
        let clarification: Option<AnnexClarification<'_>> = $clarification;
        let mut base = super::common::FineBase::default();
        if let Some(c) = clarification {
            let columns = vec![$(
                ClarifyColumn {
                    current: f.$cur,
                    filed: $form::$cur,
                    previous: &mut f.$prev,
                    increase: &mut f.$inc,
                    split: Some([&mut f.$obj, &mut f.$oth]),
                    decrease: &mut f.$dec,
                    fine: Some(&mut f.$fine),
                    object: c.columns.$part.object,
                    due: c.columns.$part.due,
                }
            ),+];
            let years = ClarifyYears {
                previous: None,
                increase: Some(&mut f.R05G2),
                increase_other: Some(&mut f.R052G2),
                decrease: Some(&mut f.R06G2),
            };
            base = clarify(columns, years, c.prev, &c.fine, year)?;
        }
        let totals = [f.$due_year, f.R05G3, f.R06G3, f.R07G3];
        Ok::<_, Error>((f, totals, base))
    }};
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
    let all: Vec<Community> = ctx
        .catalog_items(TerritorialCommunity::CODE, None)?
        .iter()
        .map(Community::from_item)
        .collect::<Result<_>>()?;
    let served = same_office(&all, &community);
    let ids: Vec<Ref<TerritorialCommunity>> = served.iter().map(|c| c.id).collect();
    let (estates, problems) = estate_rows(ctx, &req.org, req.period.year_of(), |e| {
        ids.contains(&e.community)
    })?;
    if estates.is_empty() && problems.is_empty() {
        return Err(Error::business(format!(
            "У громаді «{}» немає об'єктів нерухомості організації, що оподатковуються у {year} році: декларацію не подають",
            community.name
        )));
    }
    let mut main = J0302108::new(J0302108Required {
        HNY: req.sequence.into(),
    });
    let from = from.or_else(|| {
        let dates: Vec<NaiveDate> = estates.iter().map(|y| y.estate.owned_from).collect();
        (!dates.iter().any(|d| d.year() < year))
            .then(|| dates.into_iter().min())
            .flatten()
    });
    // «з урахуванням уточнень з» of a clarifying declaration left empty: the day an object arose
    // or ended after the filed declaration (ЗІР 106.07 № 31297)
    let changes = changes.or_else(|| {
        common::changes_after_filed(
            req,
            estates
                .iter()
                .flat_map(|y| std::iter::once(y.estate.owned_from).chain(y.estate.owned_to)),
        )
    });
    main.HDAY2 = day_of(from);
    main.HMONTH2 = month_text_of(from);
    main.HDAY1 = day_of(changes);
    main.HMONTH1 = month_text_of(changes);
    if req.state == DocState::Clarifying {
        main.HZYP = Some(year.into());
    }
    // The objects as they stood when the declaration was filed (рядок 5.1 / 5.2).
    let filed_estates = match (&req.previous, req.state) {
        (Some(p), DocState::Clarifying) => estates_as_filed(
            ctx,
            &req.org,
            req.period.year_of(),
            |e| ids.contains(&e.community),
            p.d_fill,
        )?,
        _ => Vec::new(),
    };
    // The self-correction fine and the payment deadlines of the quarterly advances (пп. 266.10.1
    // «б» ПКУ): the fine of п. 50.1 applies only to the quarters whose advance was due before the
    // clarification.
    let clarifying = if req.state == DocState::Clarifying {
        let cal = engine::calendar::NormCalendar::load(ctx)?;
        Some((
            SelfCorrectionFine::of(ctx, req.state, req.today)?,
            quarter_advance_dues(ctx, &cal, req.period.year_of())?,
        ))
    } else {
        None
    };
    // The rest (рядок 5.2) of the quarters not due yet, and the fine in the annexes' рядок 7 by the
    // formula of ЗІР 106.07 № 41148, over all the quarters.
    let (mut not_due, mut all_quarters_fine) = (Amount::ZERO, Amount::ZERO);
    let mut annexes: Vec<FormData> = Vec::new();
    let (mut n_res, mut n_non) = (0u32, 0u32);
    let (mut res, mut non) = (AnnexTotals::default(), AnnexTotals::default());
    for c in &served {
        for residential in [true, false] {
            let rows: Vec<&EstateYear> = estates
                .iter()
                .filter(|y| y.estate.community == c.id && y.estate.residential == residential)
                .collect();
            if rows.is_empty() {
                continue;
            }
            let code = if residential {
                RESIDENTIAL
            } else {
                NON_RESIDENTIAL
            };
            // The clarification of the community's annex against the previous return.
            let clarification = if let Some((fine, [d1, d2, d3, d4])) = clarifying {
                let mut as_filed = [Amount::ZERO; 4];
                for y in filed_estates
                    .iter()
                    .filter(|y| y.estate.community == c.id && y.estate.residential == residential)
                {
                    for (q, v) in as_filed.iter_mut().zip(y.quarters) {
                        *q += v;
                    }
                }
                let [q1, q2, q3, q4] = as_filed;
                req.previous.as_ref().and_then(|p| {
                    p.forms_of(code)
                        .find(|f| f.text(J0312108::HKATOTTG.name()) == Some(c.katottg.as_str()))
                        .map(|prev| AnnexClarification {
                            prev,
                            fine,
                            columns: AnnexColumns {
                                year: AnnexColumn {
                                    object: ObjectPart::SumOfColumns,
                                    due: None,
                                },
                                q1: AnnexColumn {
                                    object: ObjectPart::AsFiled(q1),
                                    due: d1,
                                },
                                q2: AnnexColumn {
                                    object: ObjectPart::AsFiled(q2),
                                    due: d2,
                                },
                                q3: AnnexColumn {
                                    object: ObjectPart::AsFiled(q3),
                                    due: d3,
                                },
                                q4: AnnexColumn {
                                    object: ObjectPart::AsFiled(q4),
                                    due: d4,
                                },
                            },
                        })
                })
            } else {
                None
            };
            let annex = if residential {
                n_res += 1;
                let (f, totals, rest) = estate_annex!(
                    J0312108, J0312108Required, n_res, req, c, &rows, clarification,
                    surcharge: (T1RXXXXG16, R02G16),
                    annual: (T1RXXXXG17, R02G17),
                    relief: (T1RXXXXG18, T1RXXXXG19, T1RXXXXG20D, T1RXXXXG21D, T1RXXXXG22, R02G22),
                    due: (T1RXXXXG23, R02G23, R03G23),
                    quarters: [
                        (T1RXXXXG24, R02G24, R03G24),
                        (T1RXXXXG25, R02G25, R03G25),
                        (T1RXXXXG26, R02G26, R03G26),
                        (T1RXXXXG27, R02G27, R03G27)
                    ],
                    clarify: [
                        (R03G23, R04G3, R05G3, R051G3, R052G3, R06G3, R07G3, year),
                        (R03G24, R04G4, R05G4, R051G4, R052G4, R06G4, R07G4, q1),
                        (R03G25, R04G5, R05G5, R051G5, R052G5, R06G5, R07G5, q2),
                        (R03G26, R04G6, R05G6, R051G6, R052G6, R06G6, R07G6, q3),
                        (R03G27, R04G7, R05G7, R051G7, R052G7, R06G7, R07G7, q4)
                    ]
                )?;
                res.add(totals);
                if let Some((fine, _)) = clarifying {
                    not_due += rest.not_due;
                    all_quarters_fine += fine.amount_of(rest.fined + rest.not_due);
                }
                FormData::from(f).with_doc_count(n_res)
            } else {
                n_non += 1;
                let (f, totals, rest) = estate_annex!(
                    J0312208, J0312208Required, n_non, req, c, &rows, clarification,
                    annual: (T1RXXXXG16, R02G16),
                    relief: (T1RXXXXG17, T1RXXXXG18, T1RXXXXG19D, T1RXXXXG20D, T1RXXXXG21, R02G21),
                    due: (T1RXXXXG22, R02G22, R03G22),
                    quarters: [
                        (T1RXXXXG23, R02G23, R03G23),
                        (T1RXXXXG24, R02G24, R03G24),
                        (T1RXXXXG25, R02G25, R03G25),
                        (T1RXXXXG26, R02G26, R03G26)
                    ],
                    clarify: [
                        (R03G22, R04G3, R05G3, R051G3, R052G3, R06G3, R07G3, year),
                        (R03G23, R04G4, R05G4, R051G4, R052G4, R06G4, R07G4, q1),
                        (R03G24, R04G5, R05G5, R051G5, R052G5, R06G5, R07G5, q2),
                        (R03G25, R04G6, R05G6, R051G6, R052G6, R06G6, R07G6, q3),
                        (R03G26, R04G7, R05G7, R051G7, R052G7, R06G7, R07G7, q4)
                    ]
                )?;
                non.add(totals);
                if let Some((fine, _)) = clarifying {
                    not_due += rest.not_due;
                    all_quarters_fine += fine.amount_of(rest.fined + rest.not_due);
                }
                FormData::from(f).with_doc_count(n_non)
            };
            annexes.push(annex);
        }
    }
    // The main form: the annex totals by kind (рядки 5.1–5.4, 6.1–6.4, 7).
    main.R051G3 = nonzero(res.due);
    main.R052G3 = nonzero(res.increase);
    main.R053G3 = nonzero(res.decrease);
    main.R054G3 = nonzero(res.fine);
    main.R061G3 = nonzero(non.due);
    main.R062G3 = nonzero(non.increase);
    main.R063G3 = nonzero(non.decrease);
    main.R064G3 = nonzero(non.fine);
    if n_res > 0 {
        main.R07G1 = Some(n_res.into());
    }
    if n_non > 0 {
        main.R07G2 = Some(n_non.into());
    }
    let mut filled = Filled::new(main);
    for a in annexes {
        filled = filled.annex(a);
    }
    let mut filled = to_office_of(ctx, &community, filled);
    for p in problems {
        filled = filled.error("community.propertyRates", p.message());
    }
    // ЗІР 106.07 № 41148 counts the fine of рядок 7 over all the quarters (графи 4–7 of рядок 5.2)
    // and says nothing about the payment deadline: the accountant sees what the program left out
    // and why.
    if let Some((fine, _)) = clarifying
        && fine.amount_of(not_due).is_positive()
    {
        filled = filled.notice(Notice::new(
            LocaltaxNotice::SelfCorrectionFineDueQuarters,
            format!(
                "Штраф самостійного виправлення (рядок 7 додатків) — {}: лише за квартали, строк сплати авансового внеску яких на день подання минув. За квартали, строк сплати яких ще не настав, недоплати немає (п. 50.1 ПКУ: штраф — «від такої суми» недоплати), тому {} з рядка 5.2 без штрафу. ЗІР 106.07 № 41148 рахує штраф з граф 4–7 рядка 5.2 усіх кварталів — за цією відповіддю було б {}",
                kernel::format_amount_ua(res.fine + non.fine),
                kernel::format_amount_ua(not_due),
                kernel::format_amount_ua(all_quarters_fine)
            ),
        ));
    }
    if let Some(n) =
        common::new_after_deadline_warning(ctx, req, &package(), "категорія 106.07, № 31297")?
    {
        filled = filled.notice(n);
    }
    Ok(filled)
}
