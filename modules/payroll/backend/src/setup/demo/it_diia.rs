//! `demo_it_diia`: the employees' salaries and the gig specialists' acts of a resident of Дія Сіті
//! (ПДФО 5 %, ВЗ 5 %, the minimum ЄСВ), the civil contract of the second month, and the ПДФО added
//! by the Дія Сіті requirements check (the timeline is in `mod-demo/src/templates/it_diia.rs`).

use chrono::{Datelike, NaiveDate};
use engine::acc;
use engine::core_catalogs::ItemData;
use engine::demo::vol::{StaffKind, VolService};
use engine::demo::{Demo, DemoPart, TaxDue};
use engine::kinds::{Item, Tax};
use engine::people::position::PositionData;
use engine::prelude::*;
use engine::typed::{AnyDocRef, Body, Kind, Ref, TypedRow};
use kernel::Exact;
use serde::{Deserialize, Serialize};

use super::{opening_cr, push_opening, tax};
use crate::hr::model::catalogs::position::{POSITION, PositionProfession};
use crate::hr::model::catalogs::profession::{Profession, ProfessionData};
use crate::payroll::documents::diia_limit_opening::{
    DiiaLimitOpening, DiiaLimitOpeningLine, DiiaLimitOpeningTables,
};
use crate::payroll::documents::gph_act::GphActHeader;
use crate::payroll::model::catalogs::gph_contract::{GphContract, GphContractKind};

const T: &str = "demo_it_diia";

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.demo(DemoPart::setup(
        T,
        15,
        "Дія Сіті: вид діяльності послуг (ч. 4 ст. 5 Закону № 1667-IX)",
        activities,
    ))
    .demo(DemoPart::setup(
        T,
        35,
        "Професія за класифікатором для посади розробника",
        professions,
    ))
    .demo(DemoPart::setup(T, 40, "Гіг-контракти року", gig_contracts))
    .demo(
        DemoPart::setup(
            T,
            56,
            "Обсяг: вид діяльності послуг (ч. 4 ст. 5 Закону № 1667-IX)",
            volume_activities,
        )
        .volume(),
    )
    .demo(DemoPart::setup(
        T,
        50,
        "Зарплата попереднього місяця і податки з неї на початок обліку",
        opening,
    ))
    .demo(DemoPart::setup(
        T,
        55,
        "Дохід спеціалістів Дія Сіті до початку обліку (ліміт 240 000 €)",
        limit_opening,
    ))
    // The Month parts handle the later years themselves (the routine every month, the events of the
    // story by its months).
    .demo(
        DemoPart::month(
            T,
            50,
            "Зарплата попереднього місяця, ПДФО і ВЗ до сплати",
            wages,
        )
        .on_day(super::WAGES_DAY)
        .multi_year(),
    )
    .demo(
        DemoPart::month(T, 80, "ЄСВ попереднього місяця до сплати", esv)
            .on_day(TAX_DAY)
            .multi_year(),
    )
    .demo(
        DemoPart::month(
            T,
            86,
            "ПДФО, донарахований перевіркою вимог Дія Сіті, до сплати",
            surcharge,
        )
        .on_day(TAX_DAY)
        .multi_year(),
    )
    .demo(DemoPart::month(T, 120, "Договір ЦПХ, акт і виплата", civil_contract).multi_year())
    .demo(
        DemoPart::month(
            T,
            245,
            "Січень: гіг-контракти нового року",
            gig_contracts_of_year,
        )
        .multi_year(),
    )
    .demo(
        DemoPart::month(
            T,
            250,
            "Акт першого гіг-спеціаліста, виплата",
            |d| gig_act(d, 0),
        )
        .multi_year(),
    )
    .demo(
        DemoPart::month(
            T,
            270,
            "Акт другого гіг-спеціаліста, виплата",
            |d| gig_act(d, 1),
        )
        .multi_year(),
    )
    .demo(
        DemoPart::month(
            T,
            290,
            "Нарахування зарплати за місяць",
            super::calculate_part,
        )
        .multi_year(),
    );
}

/// The 20th: the previous month's ЄСВ that the payouts left unpaid (абз. 1 ч. 8 ст. 9 Закону
/// № 2464-VI) and the ПДФО added by the Дія Сіті requirements check (ПКУ пп. 170.14¹.5) are due.
/// With the volume on, the parts run on that day (`.on_day`, like [`super::WAGES_DAY`]).
const TAX_DAY: engine::demo::DemoDay = engine::demo::DemoDay::Of(20);

/// The activity kinds of the company's services (ч. 4 ст. 5 Закону № 1667-IX; the field of
/// [`crate::payroll::queries::diia::qualified`]): development to order and the subcontractor's
/// testing are п. 1 (комп'ютерне програмування), the SaaS subscription is п. 3 (програмні продукти
/// «онлайн»), the office rent is not qualified. The demo sells only development, so the quarter's
/// share of qualified income is 100 %.
fn activities(demo: &mut Demo<'_, '_>) -> Result<()> {
    use crate::payroll::queries::diia::qualified::{ACTIVITY_FIELD, NOT_QUALIFIED};
    for (role, kind) in [
        ("item.development", "IT_PROGRAMMING"),
        ("item.subcontract", "IT_PROGRAMMING"),
        ("item.subscription", "ONLINE_SOFTWARE"),
        ("item.rent", NOT_QUALIFIED),
    ] {
        let Some(id) = demo.find_ref(role) else {
            continue;
        };
        let item = demo.ctx.read().catalog_item_of(Item::CODE, &id)?;
        let mut data = item.data;
        data.insert(ACTIVITY_FIELD.into(), Value::String(kind.into()));
        super::save_card::<Item>(demo, Some(id), None, &item.name, &data)?;
    }
    Ok(())
}

/// The kind of activity of the services the volume layer sells, by the class of ДКПП of the card:
/// class 62 «Комп'ютерне програмування, консультування та пов'язана з ними діяльність» is п. 1
/// ч. 4 ст. 5 Закону № 1667-IX, another one (the design of the interfaces, 74.10) is not a kind of
/// activity of the part. What the company only buys is never the subject of a sale: no value.
fn volume_activities(demo: &mut Demo<'_, '_>) -> Result<()> {
    use crate::payroll::queries::diia::qualified::{ACTIVITY_FIELD, NOT_QUALIFIED};
    for s in demo.vol::<VolService>()? {
        if !s.price.is_positive() {
            continue;
        }
        let item = demo.ctx.read().catalog_item_of(Item::CODE, &s.item)?;
        let programming = item
            .data
            .read(ItemData::F.dkpp)?
            .is_some_and(|c| c.starts_with("62."));
        let kind = if programming {
            "IT_PROGRAMMING"
        } else {
            NOT_QUALIFIED
        };
        let mut data = item.data;
        data.insert(ACTIVITY_FIELD.into(), Value::String(kind.into()));
        super::save_card::<Item>(demo, Some(s.item), None, &item.name, &data)?;
    }
    Ok(())
}

/// A person from the template's `staff` value, with the employment and the pay of the three months
/// (as text from the template: the price of a contract keeps it as written).
#[derive(Deserialize)]
struct Person {
    employee: Id,
    #[serde(default)]
    employment: Option<StaffKind>,
    #[serde(default)]
    pay: Vec<String>,
}

impl Person {
    /// The pay for month `i` of the story.
    fn pay(&self, i: usize) -> Result<Amount> {
        // saturate: demo data: the generator of a fictional company fills in what its own data
        // leave empty
        let text = self.pay.get(i).map(String::as_str).unwrap_or_default();
        text.parse()
            .map_err(|_| Error::internal(format!("некоректна сума «{text}» у шаблоні")))
    }
}

fn people(demo: &Demo<'_, '_>) -> Result<Vec<Person>> {
    Ok(serde_json::from_value(demo.need("staff")?.clone())?)
}

fn of_kind(demo: &Demo<'_, '_>, employment: StaffKind) -> Result<Vec<Person>> {
    Ok(people(demo)?
        .into_iter()
        .filter(|p| p.employment == Some(employment))
        .collect())
}

/// Net salaries of the month before the first one: salary × (1 − 5 % − 5 %).
fn opening_net(p: &Person) -> Result<Amount> {
    Ok(super::net(p.pay(0)?, 90))
}

/// Positions whose name in the orders differs from the professional title of ДК 003:2010: (position
/// code, professional title, КП code).
const PROFESSIONS: [(&str, &str, &str); 1] = [("senior_developer", "Інженер-програміст", "2132.2")];

/// The classifier professions for the template's positions: the position «Провідний розробник
/// програмного забезпечення» of the orders is the profession «Інженер-програміст» (2132.2). Д5
/// графа 13 gets the profession and графа 15 the position (Порядок № 4, розд. II, підрозд. 2,
/// п. 5).
fn professions(demo: &mut Demo<'_, '_>) -> Result<()> {
    for (code, title, kp) in PROFESSIONS {
        let Some(pos) = demo.ctx.catalog_by_code(POSITION, code)? else {
            continue;
        };
        let f = ProfessionData::F;
        let card = Body::new()
            .set(f.kp_code, kp.to_string())
            .set(f.edition, "Зміна № 17".to_string());
        let profession = super::save_card::<Profession>(demo, None, None, title, &card.into_row())?;
        let data = Body::from_row(pos.data.clone())
            .set(PositionProfession::F.profession, Ref::new(profession))
            .set(PositionData::F.classifier_code, kp.to_string());
        super::save_card_of(
            demo,
            POSITION,
            Some(pos.id),
            Some(&pos.code),
            &pos.name,
            &data.into_row(),
        )?;
    }
    Ok(())
}

/// The gig contracts for the year (Закон № 1667-IX): the company is a resident on their date.
/// Roles: `contract.gig.<n>`.
fn gig_contracts(demo: &mut Demo<'_, '_>) -> Result<()> {
    let y = demo.year;
    // 10 January, or the first day of the calendar if it starts earlier in the year.
    let date = NaiveDate::from_ymd_opt(y, 1, 10)
        .ok_or_else(|| Error::internal("дата"))?
        .min(demo.plan().start.first_day());
    gig_contracts_from(demo, date, "")
}

/// January of a year after the story: the gig contracts of the year, numbered «ГК-<n>/<рік>».
fn gig_contracts_of_year(demo: &mut Demo<'_, '_>) -> Result<()> {
    if super::in_story_year(demo) || demo.month != 1 {
        return Ok(());
    }
    let (d1, suffix) = (demo.day(1)?, format!("/{}", demo.year));
    gig_contracts_from(demo, d1, &suffix)
}

fn gig_contracts_from(demo: &mut Demo<'_, '_>, date: NaiveDate, suffix: &str) -> Result<()> {
    let org = demo.org;
    let to = NaiveDate::from_ymd_opt(date.year(), 12, 31).ok_or_else(|| Error::internal("дата"))?;
    for (n, p) in of_kind(demo, StaffKind::Gig)?.iter().enumerate() {
        let number = format!("ГК-{}{suffix}", n + 1);
        let data = super::contract_data(
            org,
            GphContractKind::Gig,
            Ref::new(p.employee),
            &number,
            "Розроблення програмного забезпечення за завданнями замовника",
            (date, date, to),
            None,
        );
        let name = format!("Гіг-контракт № {number}");
        let contract = super::save_card::<GphContract>(demo, None, None, &name, &data)?;
        demo.set_ref(&format!("contract.gig.{n}"), contract);
    }
    Ok(())
}

/// The previous month's salaries, paid on the 5th: 260 000 × 90 % = 234 000.00; ПДФО 5 % and ВЗ 5 %
/// of 260 000.00; the ЄСВ is the minimum contribution 22 % × 8 647.00 = 1 902.34 of the five
/// specialists.
fn opening(demo: &mut Demo<'_, '_>) -> Result<()> {
    for p in of_kind(demo, StaffKind::Staff)? {
        push_opening(
            demo,
            &[opening_cr(acc::WAGES, p.employee, opening_net(&p)?)],
        )?;
    }
    super::opening_taxes(
        demo,
        Amount::from_int(13_000),
        Amount::from_int(13_000),
        "9511.70".parse()?,
    )
}

/// The income at 5 % of the five specialists (the employees and the gig specialists) from 1 January
/// to the start of accounting, for the annual limit of 240 000 € (ПКУ пп. 170.14¹.3; the document
/// `payroll.diia_limit_opening`). The company has been a resident since March of the year before,
/// so every month of the year before the start is at 5 %; the pay of the first month of the story
/// stands for each of them (invented figures). Without it every closing of the year names the five
/// as «not counted». A story that starts in January has nothing before it.
fn limit_opening(demo: &mut Demo<'_, '_>) -> Result<()> {
    let start = demo.plan().start.first_day();
    let months = start.month() - 1;
    if months == 0 {
        return Ok(());
    }
    let mut rows = Vec::new();
    for p in people(demo)? {
        if !matches!(p.employment, Some(StaffKind::Staff | StaffKind::Gig)) {
            continue;
        }
        let pay = p.pay(0)?;
        let mut amount = Amount::ZERO;
        for _ in 0..months {
            amount += pay;
        }
        rows.push(DiiaLimitOpeningLine {
            employee: Ref::new(p.employee),
            amount,
        });
    }
    demo.post(
        DiiaLimitOpening::CODE,
        start,
        Value::Object(Row::new()),
        super::table(DiiaLimitOpeningTables::F.rows, &rows),
    )?;
    Ok(())
}

/// 5th: the previous month's salaries (in the first month of the calendar, those of the opening
/// balances), with ПДФО and ВЗ due.
fn wages(demo: &mut Demo<'_, '_>) -> Result<()> {
    let bank = demo.r("bank.current")?;
    // The 5th, or the working day before it (ч. 2 ст. 115 КЗпП).
    let d5 = demo.day_of(super::WAGES_DAY)?;
    let prev = demo.prev_period()?;
    let (pdfo, levy) = if demo.calendar_index() == 0 {
        let mut rows = Vec::new();
        for p in of_kind(demo, StaffKind::Staff)? {
            rows.push((p.employee, opening_net(&p)?));
        }
        // The month of the salary: paid on time, it is in the 4ДФ of that month.
        super::post_opening_wages(
            demo,
            d5,
            &format!("Заробітна плата за {}", prev.label_ua()),
            bank,
            prev,
            &rows,
        )?;
        (Amount::from_int(13_000), Amount::from_int(13_000))
    } else {
        let accrual_id = super::posted_accrual(demo, prev)?;
        let accrual = super::get_doc(demo, accrual_id)?;
        super::pay_month(demo, AnyDocRef(accrual_id), prev, d5, Ref::new(bank))?;
        super::withheld_all(&accrual)?
    };
    let (slack_pdfo, slack_levy) = super::take_slack(demo, d5)?;
    super::owe_withheld(demo, d5, bank, pdfo - slack_pdfo, levy - slack_levy)?;
    if demo.calendar_index() == 0 {
        // The ЄСВ of the opening balances is paid on the 20th ([`esv`]).
        return Ok(());
    }
    // The ЄСВ on the wages is paid with them (абз. 2 ч. 8 ст. 9 Закону № 2464-VI).
    super::owe_esv(demo, d5, bank, None, Amount::ZERO)
}

/// 20th: the ЄСВ that the payouts left unpaid (accrued on 651 and neither paid nor left due yet):
/// the opening balances in the first month; later, nothing if the wages and the acts were paid with
/// their ЄСВ (абз. 2 ч. 8 ст. 9 Закону № 2464-VI).
fn esv(demo: &mut Demo<'_, '_>) -> Result<()> {
    let (date, bank) = (demo.day(20)?, demo.r("bank.current")?);
    super::owe_esv(demo, date, bank, None, Amount::ZERO)
}

/// 20th: the ПДФО added by the previous month's closing (a month that did not meet the 1 200 €
/// requirement, ПКУ пп. 170.14¹.5).
fn surcharge(demo: &mut Demo<'_, '_>) -> Result<()> {
    if demo.calendar_index() == 0 {
        return Ok(());
    }
    let (org, period) = (demo.org, demo.prev_period()?);
    let compliance: Compliance = serde_json::from_value(demo.call(
        "payroll.diiaCityCompliance.get",
        serde_json::to_value(OrgPeriod { org, period })?,
    )?)?;
    // saturate: demo data: the generator of a fictional company fills in what its own data
    // leave empty
    let surcharge = compliance.surcharge.unwrap_or(Amount::ZERO);
    if surcharge.is_positive() {
        let (date, bank) = (demo.day(20)?, demo.r("bank.current")?);
        let pdfo = tax(demo, Tax::PDFO)?;
        demo.owe(TaxDue::new(date, bank, pdfo, surcharge)?);
    }
    Ok(())
}

/// The parameters of `payroll.diiaCityCompliance.get`.
#[derive(Serialize)]
struct OrgPeriod {
    org: Id,
    period: Period,
}

/// The answer of `payroll.diiaCityCompliance.get` (only the PDFO added is read).
#[derive(Deserialize)]
struct Compliance {
    #[serde(default)]
    surcharge: Option<Amount>,
}

/// The second month: a civil contract with a designer (not a specialist of Дія Сіті —
/// пп. 14.1.283 ПКУ): ПДФО 18 %, ВЗ 5 %, ЄСВ 22 %.
fn civil_contract(demo: &mut Demo<'_, '_>) -> Result<()> {
    if demo.index() != 1 {
        return Ok(());
    }
    let m = demo.month;
    let Some(p) = of_kind(demo, StaffKind::Contractor)?.into_iter().next() else {
        return Ok(());
    };
    // Paid on the 22nd, or on the working day before it, not before the act.
    let (d1, d20) = (demo.day(1)?, demo.day(20)?);
    let d22 = working_by(demo, demo.day(22)?)?.max(d20);
    // saturate: demo data: the generator of a fictional company fills in what its own data
    // leave empty
    let price = p.pay.get(1).map(String::as_str).unwrap_or_default();
    let data = super::contract_data(
        demo.org,
        GphContractKind::Gph,
        Ref::new(p.employee),
        &format!("Д-{m:02}"),
        "Розроблення дизайну інтерфейсу мобільного застосунку",
        (d1, d1, d20),
        Some(price),
    );
    let name = format!("Договір ЦПХ № Д-{m:02}");
    let contract = super::save_card::<GphContract>(demo, None, None, &name, &data)?;
    let act = super::post_act(
        demo,
        contract,
        (d1, d20),
        "Дизайн інтерфейсу мобільного застосунку",
        template_price(price)?,
    )?;
    pay_act(demo, &act, d22)
}

/// The gig act `n` of the month (the gig contract, Дія Сіті), paid the same day with ПДФО 5 % and
/// ВЗ 5 % withheld (пп. 168.1.2 ПКУ), the taxes left due. The amounts are those of the story's
/// three months; a month outside it repeats the first (the usual month, not the deliberately low
/// one).
fn gig_act(demo: &mut Demo<'_, '_>, n: usize) -> Result<()> {
    let m = demo.month;
    let in_story = demo.story().contains(demo.running_period()?);
    let index = if in_story { demo.index() } else { 0 };
    let gigs = of_kind(demo, StaffKind::Gig)?;
    let Some(p) = gigs.get(n) else {
        return Ok(());
    };
    let Some(amount) = (0..)
        .zip(&p.pay)
        .find_map(|(k, pay)| (k == index).then_some(pay))
        .or(p.pay.first())
        .cloned()
    else {
        return Ok(());
    };
    let contract = demo.r(&format!("contract.gig.{n}"))?;
    // The month's act is signed and paid on its last working day: a bank payment on a day off is
    // not a payment on a working day (31.10.2026 is a Saturday, so the 30th).
    let (d1, last) = (demo.day(1)?, working_by(demo, demo.last_day(m)?)?);
    let label = demo.period(m)?.label_ua();
    let act = super::post_act(
        demo,
        contract,
        (d1, last),
        &format!("Розроблення програмного забезпечення за {label}"),
        template_price(&amount)?,
    )?;
    pay_act(demo, &act, last)
}

/// `d`, or the nearest working day before it by the calendar of the build (the rule of the pay
/// days, `engine::meta::base_date::working_on_or_before`).
fn working_by(demo: &Demo<'_, '_>, d: NaiveDate) -> Result<NaiveDate> {
    let read = demo.ctx.read();
    engine::meta::base_date::working_on_or_before(d, &mut |day| {
        engine::meta::base_date::is_working_day(&read, day)
    })
}

/// A price of the template (`"20000"`): the price of a work with the digits as written and its
/// amount.
fn template_price(text: &str) -> Result<(Exact, Amount)> {
    let bad = || Error::internal(format!("некоректна сума «{text}» у шаблоні"));
    let price: Exact = serde_json::from_value(Value::String(text.into())).map_err(|_| bad())?;
    Ok((price, text.parse().map_err(|_| bad())?))
}

/// Pays an act of a gig or civil contract «на підставі» it; the withheld ПДФО and ВЗ due.
fn pay_act(demo: &mut Demo<'_, '_>, act: &Document, date: NaiveDate) -> Result<()> {
    let bank = demo.r("bank.current")?;
    super::pay_based_on(demo, AnyDocRef(act.id), date, Ref::new(bank))?;
    let f = GphActHeader::F;
    // saturate: demo data: the generator of a fictional company fills in what its own data
    // leave empty
    let pdfo = act.header.read(f.pdfo)?.unwrap_or(Amount::ZERO);
    // saturate: demo data: the generator of a fictional company fills in what its own data
    // leave empty
    let levy = act.header.read(f.military_levy)?.unwrap_or(Amount::ZERO);
    super::owe_withheld(demo, date, bank, pdfo, levy)?;
    // The ЄСВ the act charged is paid with its payout (абз. 2 ч. 8 ст. 9 Закону № 2464-VI).
    super::owe_esv(demo, date, bank, None, Amount::ZERO)
}
