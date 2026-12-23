//! The demo templates that a database is created from: `demo.template.list` lists them, and
//! `demo.seed {template, year}` creates them.
//!
//! | Code | Company | Modules |
//! |---|---|---|
//! | `demo_trade` | ТОВ «Приклад Трейд»: wholesale, VAT payer, FIFO | trade, inventory, cash, vat, assets, payroll, closing |
//! | `demo_trade_retail` | the same year plus a shop accounted at sale prices from November (RTL-1 in December) | + retail |
//! | `demo_production` | ТОВ «Приклад Виробництво»: a bakery, VAT payer, weighted average | + production |
//! | `demo_fop3` | ФОП Тестова О. І.: single tax group 3, 5 %, not a VAT payer, services, one employee | cash, payroll, fop, closing |
//! | `demo_it_diia` | ТОВ «Приклад Софт»: IT company, resident of Дія Сіті, capital withdrawal tax, VAT payer; the last three months of a year | trade, cash, vat, assets, payroll, closing |
//!
//! By default the demo year is the last finished year; the years from 2025 up to the previous one
//! are offered as whole years. The current year is offered too, but only **up to the last finished
//! month** (the payroll tax report J0500111 applies from 07.2026, so a user needs demo data of the
//! current year). For the current year, `demo.seed` runs the scenario from January to the month
//! before today, closes those months and does not close the year, so the current month and the rest
//! of the year stay open for the user's own documents (a seeded month is closed and locked). A year
//! that has not begun is rejected. A template whose own operations come late in the year (the shop
//! of `demo_trade_retail` opens in November) is offered for whole years only.
//!
//! `demo.seed {through: "YYYY-MM"}` limits the story to a finished month ([`story_limit`]): it has
//! the same months on any later day, so a check that compares the numbers of a demo database (the
//! evaluation of the assistant, a release deck) does not break when a new month begins. A year
//! limited before December is not closed even when it is finished; its last seeded month is the
//! working period.
//!
//! A template with a `span` seeds only the last months of a year, not the whole year
//! (`demo_it_diia`: three months; the opening balances are dated the day before): October–December
//! for a whole year (the year is closed), or the three months up to the last finished month of the
//! current year (offered once three months of it have passed). A template with a `first_year` later
//! than [`FIRST_YEAR`] is not offered for the earlier years (`demo_it_diia` needs the payroll tax
//! report J0500111 of 07.2026 and the Дія Сіті rules of 2026). Its default year is the last
//! finished year if the template is offered for it, else its latest year.
//!
//! `periods` describes every offered year: the seeded months and the working period that the client
//! opens after creation, which is the last seeded month (December of a whole year, the last
//! finished month of the current year). `years`, `defaultYear` and `workingPeriodHint` (of the
//! default year) are kept for the clients that read only them.

mod cards;
pub mod fop3;
pub mod it_diia;
pub mod people;
pub mod production;
pub mod trade;
pub mod volume;

use chrono::{Datelike, NaiveDate};
use engine::demo::{Cutoff, StoryMonths, Volume};
use engine::{ModuleBuilder, WriteCtx};
use kernel::{Id, Month, Period};
use schemars::JsonSchema;
use serde::Serialize;

/// The template codes belong to the core (`engine::demo::DemoTemplate`): the server creates a
/// database from them without naming any module.
pub use engine::demo::{
    DEMO_FOP3, DEMO_IT_DIIA, DEMO_PRODUCTION, DEMO_TRADE, DEMO_TRADE_RETAIL, DemoTemplate,
};

/// First year a demo can be seeded for: the built-in norms of the legislation start in 2025.
pub const FIRST_YEAR: i32 = 2025;
/// Last year the scenarios are written for.
pub const LAST_YEAR: i32 = 2030;

/// A year a template can be seeded for, as `demo.template.list` describes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DemoTemplateYear")]
pub struct YearPeriod {
    pub year: i32,
    /// First and last seeded month (`YYYY-MM`).
    pub from: String,
    pub to: String,
    /// `true` for the current year seeded up to the last finished month.
    pub partial: bool,
    /// The working period the client opens after creation (`YYYY-MM`): the last seeded month.
    pub working_period_hint: String,
    /// What the database will contain, for the creation dialog.
    pub label: String,
}

/// A template as `demo.template.list` returns it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DemoTemplate")]
pub struct TemplateInfo {
    pub code: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    /// The company in three short lines, to help someone who sees the program for the first time
    /// choose.
    pub card: TemplateCard,
    pub available: bool,
    /// Why the template cannot be used (missing modules); absent when it is available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Years that can be seeded, oldest first (the current year, if offered, is the last one).
    pub years: Vec<i32>,
    /// Year seeded when the request names none: the last finished year.
    pub default_year: i32,
    /// Every year of `years` with its seeded months and working period.
    pub periods: Vec<YearPeriod>,
    /// The working period the client opens after creation (`YYYY-MM`) for the default year.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub working_period_hint: Option<String>,
    /// Name of the organization the template creates.
    pub org_name: &'static str,
    /// Modules the template needs.
    // Those that write its parts or take part in it ([`modules_of`]).
    pub modules: Vec<String>,
    /// The database with the volume layer (`demo.seed {volume: "FULL"}`) on today's default cutoff;
    /// absent if the template's first year has not begun.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<VolumeOffer>,
}

/// The company of a template in three short lines (`description` tells the whole story of the
/// demo year; here is only what an accountant chooses by).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DemoTemplateCard")]
pub struct TemplateCard {
    /// What the company does.
    pub business: &'static str,
    /// Its taxation and whether it pays VAT.
    pub taxation: &'static str,
    /// Whose work the example resembles and what it shows.
    pub suits: &'static str,
}

/// What `demo.seed {volume}` creates from a template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DemoTemplateVolume")]
pub struct VolumeOffer {
    /// The first month of the calendar ([`volume_start`]).
    pub from: String,
    /// The default cutoff: yesterday.
    pub through: String,
    /// The working period after creation.
    pub working_period_hint: String,
    /// What the database will contain, for the creation dialog.
    pub label: String,
    pub estimate: VolumeEstimate,
    /// Whether a prebuilt image of the database is shipped.
    pub image: bool,
}

/// The size of a full volume database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DemoTemplateVolumeEstimate")]
pub struct VolumeEstimate {
    /// Documents, about.
    pub documents: u32,
    /// Months of the calendar, the open month of the cutoff included.
    pub months: u32,
}

/// The first month of a volume database's calendar: January of the template's first year, even for
/// `demo_it_diia`, whose story runs in October–December of 2026. In a volume database its opening
/// is dated 31.12.2025, and the months before the story hold the routine operations and the volume.
pub fn volume_start(template: &Template) -> Period {
    Period::new(template.first_year, 1).unwrap_or_else(|_| Period::of(NaiveDate::MIN))
}

/// The story months in a volume database: the template's first year, from its first story month
/// (October for the three months of `demo_it_diia`) to December, or to the month of the cutoff if
/// it falls inside that year.
pub fn story_months(template: &Template, through: Cutoff) -> StoryMonths {
    let year = template.first_year;
    let last = through.period();
    StoryMonths {
        year,
        first: first_month(template, 12),
        through: if last.year() == year {
            last.month()
        } else {
            12
        },
    }
}

/// The volume database of `template` on `today` (`None` if yesterday is before its calendar).
pub fn volume_offer(template: &Template, today: NaiveDate) -> Option<VolumeOffer> {
    let start = volume_start(template);
    let through = Cutoff::yesterday(today);
    if through.last_date() < start.first_day() || start.year() > LAST_YEAR {
        return None;
    }
    // saturate: demo database: the generator's own value, not an accounting fact
    let months = u32::try_from(start.months_until(through.period()) + 1).unwrap_or(0);
    let closed = if through.completes(through.period()) {
        months
    } else {
        months.saturating_sub(1)
    };
    let open = if closed < months {
        format!(
            ", {} відкритий до {}",
            through.period().month_of().label_ua(),
            through.last_date().format("%d.%m.%Y")
        )
    } else {
        String::new()
    };
    let documents = template.volume_per_month.saturating_mul(months);
    Some(VolumeOffer {
        from: start.to_string(),
        through: through.to_string(),
        working_period_hint: through.period().to_string(),
        label: format!(
            "З {} {} року: {}{open}; близько {documents} документів",
            MONTHS_GENITIVE[usize::from(start.month_of().index0())],
            start.year(),
            kernel::words::counted(
                u64::from(closed),
                ["закритий місяць", "закриті місяці", "закритих місяців"]
            )
        ),
        estimate: VolumeEstimate { documents, months },
        image: false,
    })
}

/// The static description of a template.
#[derive(Debug, Clone, Copy)]
pub struct Template {
    pub code: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub card: TemplateCard,
    pub org_name: &'static str,
    /// ЄДРПОУ / РНОКПП of that organization: a second seeding of the template is refused by it
    /// (`scenario::refuse_twice`) before the task starts.
    pub org_code: &'static str,
    /// Month of the demo year the client opens after creation.
    pub working_month: u32,
    /// The current year can be seeded up to the last finished month (see the module
    /// documentation).
    pub current_year: bool,
    /// The first year the template is offered for.
    pub first_year: i32,
    /// Seeded months: `None` means the year from January, `Some(n)` the last `n` months up to the
    /// last seeded month (see the module documentation).
    pub span: Option<u32>,
    /// Creates the organization of the template (rejecting a second seeding), in a volume mode with
    /// the size of the profile (`volume`); the rest of the template is the parts that the modules
    /// register (`engine::demo`). `start` is the first day of accounting on the card
    /// (`accountingStartDate`) of a database that does not start on 1 January ([`Start::MidYear`]);
    /// with `None` the card has none.
    pub organization: fn(&mut WriteCtx<'_>, Volume, Option<NaiveDate>) -> engine::Result<Id>,
    /// Documents per month of a full volume database, for the estimate of `demo.template.list` (the
    /// profiles of the templates refine it).
    pub volume_per_month: u32,
}

/// The start of accounting of a demo database (`demo.seed {accountingStart}`): the values of the
/// `accountingStart` dimension of the readiness matrix. With `MidYear` the organization keeps its
/// books in the program from 1 July of the demo year: the card's `accountingStartDate` is 01.07,
/// the opening balances are dated 30.06, the story runs from July to the last seeded month, and the
/// first year in the program is not whole (the annual forms, the year closing, and the averages and
/// limits of a year see only the months in the program: the class of findings «перший рік у
/// програмі не з 1 січня»). `YearStart` is the database without `accountingStartDate` on the card:
/// the books from the earliest date.
///
/// The codes of the parameter are the ones the dictionary uses to name the values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, engine::CodeEnum)]
pub enum Start {
    #[default]
    #[value(code = "YEAR_START")]
    YearStart,
    #[value(code = "MID_YEAR")]
    MidYear,
}

impl Start {
    /// The month of the year accounting starts in.
    pub fn month(self) -> u32 {
        match self {
            Start::YearStart => 1,
            Start::MidYear => 7,
        }
    }

    /// The `accountingStartDate` of the card in `year`: `None` for a database that starts on 1
    /// January.
    pub fn date(self, year: i32) -> Option<NaiveDate> {
        match self {
            Start::YearStart => None,
            Start::MidYear => NaiveDate::from_ymd_opt(year, self.month(), 1),
        }
    }
}

/// Registers the parts of the templates written by this crate: the master data of the core
/// catalogs, the opening balances and the demo people in the roles of the seed ([`people`]).
pub fn register(m: &mut ModuleBuilder<'_>) {
    trade::register(m);
    production::register(m);
    fop3::register(m);
    it_diia::register(m);
    volume::register(m);
    people::register(m);
}

/// The accounting policy with the sections the parts of the modules left in `policy.sections`
/// (`[{section, value}]`, e.g. `{section: "costs", value: {scheme: …}}`), in their order.
pub(crate) fn with_sections(
    demo: &engine::demo::Demo<'_, '_>,
    mut policy: engine::AccountingPolicy,
) -> engine::AccountingPolicy {
    for s in demo.list("policy.sections") {
        let Some(section) = s["section"].as_str() else {
            continue;
        };
        // Two parts of one module write the keys of one section: merged, a later key wins.
        policy.merge_json(section, s["value"].clone());
    }
    policy
}

/// Seeds the NBU rates of `currency` in a demo database: every point `(date, rate)` of the template
/// and, for every working day from the first point to the end of the last seeded month, the rate of
/// the last point on or before that day. So every currency operation of the demo finds the rate of
/// its date, and `engine.rate_for_currency_operation` has nothing to report (НП(С)БО 21 п. 5: за
/// курсом на дату операції; постанова Правління НБУ від 10.12.2019 № 148 розд. III п. 10: the NBU
/// sets the rate every working day). The values are those of the template, so no exchange
/// difference changes. A weekend keeps the rate of the preceding Friday.
pub(crate) fn seed_rates(
    demo: &mut engine::demo::Demo<'_, '_>,
    currency: &str,
    points: &[(NaiveDate, String)],
) -> engine::Result<()> {
    let mut points: Vec<(NaiveDate, String)> = points.to_vec();
    points.sort_by_key(|(d, _)| *d);
    let Some(first) = points.first().map(|(d, _)| *d) else {
        return Ok(());
    };
    // The last seeded date: the end of the last seeded month, or the cutoff of a volume database.
    let until = demo.last_date();
    let mut daily = Vec::new();
    for day in first.iter_days().take_while(|d| *d <= until) {
        let at = points.iter().rfind(|(d, _)| *d <= day);
        if let Some((point, rate)) = at
            && (*point == day || kernel::dates::is_weekday(day))
        {
            daily.push((day, rate.clone()));
        }
    }
    // The points after the seeded months stay as the template wrote them.
    daily.extend(points.into_iter().filter(|(d, _)| *d > until));
    for (date, rate) in daily {
        demo.call("rates.set", crate::rpc::rates_set(currency, date, &rate)?)?;
    }
    Ok(())
}

/// All templates in the order the client shows them.
pub const TEMPLATES: [Template; 5] = [
    Template {
        code: DEMO_TRADE,
        label: "ТОВ «Приклад Трейд» (торгівля)",
        description: "Оптова торгівля, платник ПДВ, ФІФО, загальна система оподаткування: документи за рік, імпорт, валюта, ОЗ, зарплата, 12 закритих місяців і закриття року",
        card: TemplateCard {
            business: "Оптова торгівля",
            taxation: "Загальна система, платник ПДВ",
            suits: "Для торгового ТОВ: склад, імпорт і валюта, основні засоби, зарплата",
        },
        org_name: trade::ORG_NAME,
        org_code: trade::ORG_EDRPOU,
        working_month: 12,
        current_year: true,
        first_year: FIRST_YEAR,
        span: None,
        organization: trade::organization,
        volume_per_month: 640,
    },
    Template {
        code: DEMO_TRADE_RETAIL,
        label: "ТОВ «Приклад Трейд» з магазином (торгівля і роздріб)",
        description: "Той самий рік оптової торгівлі і магазин з обліком товарів за цінами продажу: передача в магазин, Z-звіт (готівка і картка), еквайринг, інкасація, податкова накладна на неплатника, торгова націнка за середнім відсотком",
        card: TemplateCard {
            business: "Опт і магазин",
            taxation: "Загальна система, платник ПДВ",
            suits: "Для торгівлі з роздробом: товари за цінами продажу, каса, Z-звіти, еквайринг",
        },
        org_name: trade::ORG_NAME,
        org_code: trade::ORG_EDRPOU,
        working_month: 12,
        // The shop works in November and December only.
        current_year: false,
        first_year: FIRST_YEAR,
        span: None,
        organization: trade::organization_retail,
        volume_per_month: 480,
    },
    Template {
        code: DEMO_PRODUCTION,
        label: "ТОВ «Приклад Виробництво» (виробництво)",
        description: "Пекарня, платник ПДВ, середньозважена собівартість: вимоги на сировину, випуск за плановою собівартістю з коригуванням до фактичної, розподіл загальновиробничих витрат з нормальною потужністю, реалізація готової продукції на 701, зарплата цеху на 23 і 91, 12 закритих місяців",
        card: TemplateCard {
            business: "Виробництво, пекарня",
            taxation: "Загальна система, платник ПДВ",
            suits: "Для виробництва: сировина, випуск, собівартість, зарплата цеху",
        },
        org_name: production::ORG_NAME,
        org_code: production::ORG_EDRPOU,
        working_month: 12,
        current_year: true,
        first_year: FIRST_YEAR,
        span: None,
        organization: production::organization,
        volume_per_month: 590,
    },
    Template {
        code: DEMO_FOP3,
        label: "ФОП Тестова О. І. (група 3)",
        description: "ФОП на єдиному податку, група 3, 5 %, неплатник ПДВ, ІТ-послуги, один найманий працівник: акти, оплати на рахунок і в касу, валютна виручка, книга обліку доходів, ЄП і військовий збір щокварталу, ЄСВ за себе і за працівника, декларація платника ЄП",
        card: TemplateCard {
            business: "ФОП, послуги",
            taxation: "Єдиний податок, група 3, 5 %, без ПДВ",
            suits: "Для підприємця: акти, оплати, книга обліку доходів, ЄСВ, один працівник",
        },
        org_name: fop3::ORG_NAME,
        org_code: fop3::ORG_RNOKPP,
        working_month: 12,
        current_year: true,
        first_year: FIRST_YEAR,
        span: None,
        organization: fop3::organization,
        volume_per_month: 140,
    },
    Template {
        code: DEMO_IT_DIIA,
        label: "ТОВ «Приклад Софт» (IT, резидент Дія Сіті)",
        description: "Розроблення ПЗ, резидент Дія Сіті на особливих умовах (податок на виведений капітал 9 %), платник ПДВ, три закриті місяці: працівники і гіг-спеціалісти з ПДФО 5 % і мінімальним ЄСВ, місяць невідповідності вимозі 1 200 € з донарахуванням, ЦПХ, підрядник-ФОП, експорт послуг нерезиденту в USD (не об'єкт ПДВ), продаж валюти, акт і ПН українському замовнику, підписка SaaS з ПН типу 14, оренда, амортизація, дивіденди з податком на виведений капітал",
        card: TemplateCard {
            business: "IT, резидент Дія Сіті",
            taxation: "Податок на виведений капітал 9 %, платник ПДВ",
            suits: "Для IT-компанії: гіг-спеціалісти, експорт послуг, валютна виручка",
        },
        org_name: it_diia::ORG_NAME,
        org_code: it_diia::ORG_EDRPOU,
        working_month: 12,
        current_year: true,
        first_year: it_diia::FIRST_YEAR,
        span: Some(it_diia::MONTHS),
        organization: it_diia::organization,
        volume_per_month: 430,
    },
];

/// The template with code `code`.
pub fn find(code: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.code == code)
}

/// Whole years a demo can be seeded for on `today`: from [`FIRST_YEAR`] to the previous year,
/// within [`LAST_YEAR`] (before the supported years the first one is still offered).
pub fn years(today: NaiveDate) -> Vec<i32> {
    let last = (today.year() - 1).clamp(FIRST_YEAR, LAST_YEAR);
    (FIRST_YEAR..=last).collect()
}

/// Year seeded when the request names none: the last finished year within the supported years.
pub fn default_year(today: NaiveDate) -> i32 {
    (today.year() - 1).clamp(FIRST_YEAR, LAST_YEAR)
}

/// The last finished month of the current year on `today` (`None` in January).
pub fn last_finished_month(today: NaiveDate) -> Option<u32> {
    today.month().checked_sub(1).filter(|m| *m >= 1)
}

/// The current year, if `template` offers it on `today` (see the module documentation).
fn current_year(template: &Template, today: NaiveDate) -> Option<i32> {
    let year = today.year();
    (template.current_year
        && year > default_year(today)
        && year >= template.first_year
        && (FIRST_YEAR..=LAST_YEAR).contains(&year)
        // saturate: demo database: the generator's own value, not an accounting fact
        && last_finished_month(today).is_some_and(|m| m >= template.span.unwrap_or(1)))
    .then_some(year)
}

/// Years `template` can be seeded for on `today`, oldest first: the whole years and the current
/// year up to the last finished month.
pub fn template_years(template: &Template, today: NaiveDate) -> Vec<i32> {
    let mut ys: Vec<i32> = years(today)
        .into_iter()
        .filter(|y| *y >= template.first_year)
        .collect();
    ys.extend(current_year(template, today));
    ys
}

/// Year `template` is seeded for when the request names none: the last finished year when the
/// template offers it, else the latest offered year ([`default_year`] when it offers none).
pub fn template_default_year(template: &Template, today: NaiveDate) -> i32 {
    let default = default_year(today);
    let ys = template_years(template, today);
    if ys.contains(&default) {
        default
    } else {
        // saturate: demo database: the generator's own value, not an accounting fact
        ys.last().copied().unwrap_or(default)
    }
}

/// The first seeded month of a year seeded up to month `through`.
pub fn first_month(template: &Template, through: u32) -> u32 {
    template
        .span
        // saturate: demo database: the generator's own value, not an accounting fact
        .map_or(1, |n| (through + 1).saturating_sub(n).max(1))
}

/// The last month seeded for `year` on `today`: December of a finished year, the last finished
/// month of the current year. Errors name the field `year`.
pub fn seeded_months(template: &Template, year: i32, today: NaiveDate) -> Result<u32, String> {
    if year < template.first_year {
        return Err(format!(
            "Шаблон «{}» створюється з {} року",
            template.label, template.first_year
        ));
    }
    if year <= default_year(today) {
        return Ok(12);
    }
    if year > today.year() {
        return Err(format!(
            "Демо-дані за {year} рік не створюються: рік ще не настав"
        ));
    }
    if !template.current_year {
        return Err(format!(
            "Шаблон «{}» створюється лише за завершений рік: його операції припадають на кінець року",
            template.label
        ));
    }
    // saturate: demo database: the generator's own value, not an accounting fact
    let span = template.span.unwrap_or(1);
    match last_finished_month(today) {
        Some(m) if m >= span => Ok(m),
        Some(_) => Err(format!(
            "Шаблон «{}» за {year} рік можна створити, коли {} року",
            template.label,
            if span == 1 {
                "завершиться перший місяць".to_string()
            } else {
                format!(
                    "завершаться перші {}",
                    kernel::words::counted(u64::from(span), ["місяць", "місяці", "місяців"])
                )
            }
        )),
        None => Err(format!(
            "Демо-дані за {year} рік можна створити з лютого: у році ще немає завершеного місяця"
        )),
    }
}

/// A refusal of [`story_limit`]: the field it names (`year` or `through`) and the message.
pub type FieldRefusal = (&'static str, String);

/// The year and the last month of a story seeded up to `through` (`demo.seed {through}` without a
/// volume, `YYYY-MM`): the months of the year from the template's first month to `through`,
/// regardless of the month `today` is in, so that a database seeded with the same limit is the same
/// database on any later day (a check that compares its numbers does not depend on the calendar).
/// Without a limit the seeding takes [`seeded_months`].
///
/// The limit is a finished month: any month of a finished year (the year is then not closed), or a
/// month of the current year up to the last finished one (a year limited before December is not
/// closed, like the current year). `year`, if given, is the year of the limit. A template with a
/// `span` needs at least that many months before the limit; a template offered for whole years only
/// (`current_year: false`) takes December only.
pub fn story_limit(
    template: &Template,
    year: Option<i32>,
    through: &str,
    today: NaiveDate,
) -> Result<(i32, u32), FieldRefusal> {
    let t = through.trim();
    let (y, m) = parse_month(t).ok_or_else(|| {
        (
            "through",
            format!(
                "Межа демо-даних без обсягу — місяць у форматі РРРР-ММ (останній місяць операцій), а не «{t}»"
            ),
        )
    })?;
    if let Some(year) = year
        && year != y
    {
        return Err((
            "through",
            format!("Межа {t} не належить до {year} року демо-даних"),
        ));
    }
    if (y, m) >= (today.year(), today.month()) {
        let (ly, lm) = if today.month() == 1 {
            (today.year() - 1, 12)
        } else {
            (today.year(), today.month() - 1)
        };
        let last = format!("{ly:04}-{lm:02}");
        return Err((
            "through",
            format!(
                "Місяць {t} ще не завершився: демо-дані засіваються лише за завершені місяці, найпізніше — по {last}"
            ),
        ));
    }
    if !(FIRST_YEAR..=LAST_YEAR).contains(&y) {
        return Err((
            "through",
            format!("Демо-дані можна створити за {FIRST_YEAR}–{LAST_YEAR} роки"),
        ));
    }
    let field = if year.is_some() { "year" } else { "through" };
    let last = seeded_months(template, y, today).map_err(|message| (field, message))?;
    if !template.current_year && m < 12 {
        return Err((
            "through",
            format!(
                "Шаблон «{}» створюється лише за весь рік: його операції припадають на кінець року",
                template.label
            ),
        ));
    }
    if let Some(span) = template.span
        && m < span
    {
        return Err((
            "through",
            format!(
                "Шаблон «{}» охоплює {}: межа — не раніше {y:04}-{span:02}",
                template.label,
                kernel::words::counted(u64::from(span), ["місяць", "місяці", "місяців"])
            ),
        ));
    }
    // A finished month is within the seeded months of its year by the checks above.
    Ok((y, m.min(last)))
}

/// `YYYY-MM` with a month 1–12.
fn parse_month(text: &str) -> Option<(i32, u32)> {
    let (y, m) = text.split_once('-')?;
    if y.len() != 4 || m.len() != 2 || !(y.chars().chain(m.chars())).all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (y, m) = (y.parse::<i32>().ok()?, m.parse::<u32>().ok()?);
    (1..=12).contains(&m).then_some((y, m))
}

/// Ukrainian names of the months in the genitive case («з січня»).
const MONTHS_GENITIVE: [&str; 12] = [
    "січня",
    "лютого",
    "березня",
    "квітня",
    "травня",
    "червня",
    "липня",
    "серпня",
    "вересня",
    "жовтня",
    "листопада",
    "грудня",
];

/// The name of month `month` (1–12) in the nominative case: the months of a template's calendar
/// ([`first_month`], [`seeded_months`]) are in range by construction.
fn month_name(month: u32) -> &'static str {
    match Month::new(month) {
        Ok(m) => m.label_ua(),
        Err(e) => unreachable!("a month of a template's calendar: {e}"),
    }
}

/// The period of `year` seeded up to month `to`.
pub fn year_period(template: &Template, year: i32, to: u32) -> YearPeriod {
    let partial = to < 12;
    let working = if partial { to } else { template.working_month };
    let from = first_month(template, to);
    let label = if from > 1 {
        let months = format!("{}–{}", month_name(from), month_name(to));
        if partial {
            format!(
                "{year} рік: {months} (вступні залишки на початок, місяці закрито, наступні відкриті)"
            )
        } else {
            format!(
                "{year} рік: {months} (вступні залишки на початок, місяці закрито) і закриття року"
            )
        }
    } else if partial {
        format!(
            "{year} рік: {}–{} (поточний рік до останнього завершеного місяця, наступні місяці відкриті)",
            Month::JANUARY.label_ua(),
            month_name(to)
        )
    } else {
        format!("{year} рік: 12 закритих місяців і закриття року")
    };
    YearPeriod {
        year,
        from: format!("{year:04}-{from:02}"),
        to: format!("{year:04}-{to:02}"),
        partial,
        working_period_hint: format!("{year:04}-{working:02}"),
        label,
    }
}

/// The working period of a template for `year` (`YYYY-MM`).
pub fn working_period(template: &Template, year: i32) -> String {
    format!("{year:04}-{:02}", template.working_month)
}

/// The modules that `template` needs, in the order of the application: those that write a part of
/// it (`engine::demo`) or take part in it without one (`engine::demo::DemoMembers`). This crate
/// keeps no list of modules: a module joins a template by registering a part of it. The parts of
/// this crate (the organization, the master data of the core, the openings) do not count as a
/// module the template needs.
pub fn modules_of(app: &engine::App, template: &Template) -> Vec<String> {
    app.demo_modules(template.code, crate::MODULE)
}

/// Why a template no module writes a part of cannot be used.
pub const NO_MODULES: &str = "не підключено модулі, що пишуть його частини";

/// The templates as `demo.template.list` returns them on `today`, with the modules each needs
/// ([`modules_of`]): a template without them is not available.
pub fn list(today: NaiveDate, modules_of: impl Fn(&Template) -> Vec<String>) -> Vec<TemplateInfo> {
    TEMPLATES
        .iter()
        .map(|t| {
            let modules = modules_of(t);
            let years = template_years(t, today);
            let default = template_default_year(t, today);
            let periods: Vec<YearPeriod> = years
                .iter()
                .filter_map(|&y| {
                    seeded_months(t, y, today)
                        // saturate: demo database: the generator's own value, not an accounting fact
                        .ok()
                        .map(|to| year_period(t, y, to))
                })
                .collect();
            let working_period_hint = periods
                .iter()
                .find(|p| p.year == default)
                .map(|p| p.working_period_hint.clone())
                .or_else(|| Some(working_period(t, default)));
            TemplateInfo {
                code: t.code,
                label: t.label,
                description: t.description,
                card: t.card,
                available: !modules.is_empty(),
                reason: modules
                    .is_empty()
                    .then(|| format!("Буде в наступній версії: {NO_MODULES}")),
                years,
                default_year: default,
                periods,
                working_period_hint,
                org_name: t.org_name,
                modules,
                volume: volume_offer(t, today),
            }
        })
        .collect()
}

/// Rows another part left in the session as JSON (`opening.accounts`) as bodies of a table.
pub(crate) fn rows(values: Vec<serde_json::Value>) -> Vec<engine::typed::Body> {
    values
        .into_iter()
        .map(|v| {
            if let serde_json::Value::Object(row) = v {
                engine::typed::Body::from_row(row)
            } else {
                engine::typed::Body::new()
            }
        })
        .collect()
}

/// A rate for the demo data, made through the checked constructor of the kernel
/// ([`kernel::FxRate::of_decimal`]: within the range of a rate, positive), not `Rate::new`.
pub fn rate(currency: kernel::Currency, value: kernel::Rate) -> engine::Result<kernel::Rate> {
    kernel::FxRate::of_decimal(currency, value.decimal(), None)
        .map(kernel::FxRate::rate)
        .map_err(|e| engine::Error::internal(format!("демо: курс {currency} «{value}»: {e}")))
}

/// A generator rate in hundredths of a hryvnia: `kopecks(4150)` is 41.50.
pub fn kopecks(hundredths: i64) -> kernel::Rate {
    // A rate has 8 decimals, so a hundredth is 10^6 of its units.
    kernel::Rate::from_scaled(hundredths * 1_000_000)
}

/// A code of a demo object, read as strictly as the input of the accountant: the same check of the
/// field (`engine::requisites::check_warning`: the check digits of ЄДРПОУ, РНОКПП, ІПН) that only
/// warns the accountant fails the seeding of a template, because a template must not give its
/// director a РНОКПП the program itself refuses. An empty code has nothing to check.
pub(crate) fn requisite(check: engine::meta::FieldCheck, code: &str) -> engine::Result<String> {
    match engine::requisites::check_warning(check, code) {
        Some(warning) => Err(engine::Error::internal(format!("демо-шаблон: {warning}"))),
        None => Ok(code.to_string()),
    }
}

/// The natural person card of a demo employee (`person`), with the sex taken from the patronymic
/// (…івна / …ївна — жіноча). J0500110 рядки 106 / 107 and Д1 графа 06 take the sex from the card,
/// so the demo databases file them without a warning.
pub(crate) fn person_card(
    demo: &mut engine::demo::Demo<'_, '_>,
    name: &str,
    rnokpp: &str,
) -> engine::Result<Id> {
    use engine::accounting::people::person::{PersonData, Sex};
    use engine::typed::{Body, Kind};
    let mut parts = name.split_whitespace();
    let (last, first, middle) = (parts.next(), parts.next(), parts.next());
    let female = middle.is_some_and(|m| m.ends_with("івна") || m.ends_with("ївна"));
    let f = PersonData::F;
    let text = |part: Option<&str>| part.map(str::to_string);
    let data = Body::new()
        .set_or_null(f.last_name, text(last))
        .set_or_null(f.first_name, text(first))
        .set_or_null(f.middle_name, text(middle))
        .set(
            f.rnokpp,
            requisite(engine::meta::FieldCheck::Rnokpp, rnokpp)?,
        )
        .set(f.sex, if female { Sex::Female } else { Sex::Male });
    demo.catalog(
        engine::accounting::people::person::Person::CODE,
        name,
        data.into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    /// Every template has a module writing its parts.
    fn all_modules(_: &Template) -> Vec<String> {
        vec!["trade".to_string()]
    }

    #[test]
    fn whole_years_end_before_the_current_one() {
        assert_eq!(years(d("2026-10-30")), vec![2025]);
        assert_eq!(years(d("2028-01-01")), vec![2025, 2026, 2027]);
        // Before the supported years the first one is still offered.
        assert_eq!(years(d("2025-06-01")), vec![2025]);
        assert_eq!(*years(d("2040-01-01")).last().unwrap(), LAST_YEAR);
        assert_eq!(default_year(d("2027-01-15")), 2026);
        assert_eq!(default_year(d("2024-06-01")), 2025);
    }

    #[test]
    fn the_current_year_is_offered_up_to_the_last_finished_month() {
        let trade = find(DEMO_TRADE).unwrap();
        let retail = find(DEMO_TRADE_RETAIL).unwrap();
        // 31 October 2026: October is not finished yet, September is the last finished month
        let today = d("2026-10-31");
        assert_eq!(last_finished_month(today), Some(9));
        assert_eq!(template_years(trade, today), vec![2025, 2026]);
        assert_eq!(seeded_months(trade, 2026, today), Ok(9));
        assert_eq!(seeded_months(trade, 2025, today), Ok(12));
        // The retail template's shop opens in November, so it is offered for whole years only.
        assert_eq!(template_years(retail, today), vec![2025]);
        let err = seeded_months(retail, 2026, today).unwrap_err();
        assert!(err.contains("лише за завершений рік"), "{err}");
        // A year that has not begun.
        let err = seeded_months(trade, 2027, today).unwrap_err();
        assert_eq!(
            err,
            "Демо-дані за 2027 рік не створюються: рік ще не настав"
        );
        // January: no finished month of the current year yet
        let jan = d("2027-01-15");
        assert_eq!(last_finished_month(jan), None);
        assert_eq!(template_years(trade, jan), vec![2025, 2026]);
        assert!(
            seeded_months(trade, 2027, jan)
                .unwrap_err()
                .contains("з лютого")
        );
        // 1 December: November is finished
        assert_eq!(seeded_months(trade, 2026, d("2026-12-01")), Ok(11));
        // Before the supported years, the first year stays a whole one.
        assert_eq!(template_years(trade, d("2025-06-01")), vec![2025]);
        assert_eq!(seeded_months(trade, 2025, d("2025-06-01")), Ok(12));
    }

    /// The limit of a story database gives the same year and months on any day after it: the
    /// database for the assistant evaluation, seeded up to October 2026, is the same in November,
    /// December and the next year, when 2026 is a finished year.
    #[test]
    fn a_limit_seeds_the_same_months_on_any_later_day() {
        let trade = find(DEMO_TRADE).unwrap();
        for today in [
            "2026-11-01",
            "2026-11-30",
            "2026-12-01",
            "2026-12-31",
            "2027-01-01",
            "2027-02-15",
            "2028-06-30",
        ] {
            assert_eq!(
                story_limit(trade, None, "2026-10", d(today)),
                Ok((2026, 10)),
                "{today}"
            );
            assert_eq!(
                story_limit(trade, Some(2026), "2026-10", d(today)),
                Ok((2026, 10)),
                "{today}"
            );
        }
        // Without a limit the months follow the calendar (the reason of the limit).
        assert_eq!(seeded_months(trade, 2026, d("2026-11-15")), Ok(10));
        assert_eq!(seeded_months(trade, 2026, d("2026-12-02")), Ok(11));
        assert_eq!(seeded_months(trade, 2026, d("2027-01-15")), Ok(12));
        // The last finished month is a limit; a month of a finished year too.
        assert_eq!(
            story_limit(trade, None, "2026-11", d("2026-12-02")),
            Ok((2026, 11))
        );
        assert_eq!(
            story_limit(trade, None, " 2025-03 ", d("2026-12-02")),
            Ok((2025, 3))
        );
    }

    #[test]
    fn a_limit_is_a_finished_month_the_template_can_seed() {
        let trade = find(DEMO_TRADE).unwrap();
        let retail = find(DEMO_TRADE_RETAIL).unwrap();
        let diia = find(DEMO_IT_DIIA).unwrap();
        let today = d("2026-12-02");
        let err = |t: &Template, year: Option<i32>, through: &str| {
            story_limit(t, year, through, today).unwrap_err()
        };
        // The current month and later.
        assert_eq!(
            err(trade, None, "2026-12"),
            (
                "through",
                "Місяць 2026-12 ще не завершився: демо-дані засіваються лише за завершені місяці, найпізніше — по 2026-11".to_string()
            )
        );
        assert_eq!(err(trade, None, "2027-03").0, "through");
        // not a month
        for bad in ["2026-10-31", "2026-13", "2026-1", "жовтень", "", "26-10"] {
            let (field, message) = err(trade, None, bad);
            assert_eq!(field, "through", "{bad}");
            assert!(message.contains("РРРР-ММ"), "{bad}: {message}");
        }
        // The given year differs from the year of the limit.
        assert_eq!(
            err(trade, Some(2025), "2026-10"),
            (
                "through",
                "Межа 2026-10 не належить до 2025 року демо-даних".to_string()
            )
        );
        // before the supported years
        assert!(err(trade, None, "2024-05").1.contains("2025–2030"));
        // The shop opens in November: a whole year only.
        assert!(err(retail, None, "2025-10").1.contains("лише за весь рік"));
        assert!(
            err(retail, None, "2026-10")
                .1
                .contains("лише за завершений рік"),
            "the current year is not offered for the retail template"
        );
        assert_eq!(story_limit(retail, None, "2025-12", today), Ok((2025, 12)));
        // The three months of the IT company: from 2026, not before March.
        assert_eq!(
            err(diia, Some(2025), "2025-11"),
            (
                "year",
                format!("Шаблон «{}» створюється з 2026 року", diia.label)
            )
        );
        // Without the year named the refusal is of the limit.
        assert_eq!(err(diia, None, "2025-11").0, "through");
        assert!(err(diia, None, "2026-02").1.contains("не раніше 2026-03"));
        assert_eq!(story_limit(diia, None, "2026-10", today), Ok((2026, 10)));
        assert_eq!(first_month(diia, 10), 8);
    }

    #[test]
    fn every_offered_year_has_its_period_and_working_month() {
        let list = list(d("2026-10-31"), all_modules);
        let by = |c: &str| list.iter().find(|t| t.code == c).unwrap();
        let trade = by(DEMO_TRADE);
        assert_eq!(trade.years, vec![2025, 2026]);
        assert_eq!(trade.default_year, 2025);
        // The default year (the last finished one) keeps its hint for the older clients.
        assert_eq!(trade.working_period_hint.as_deref(), Some("2025-12"));
        assert_eq!(trade.periods.len(), 2);
        let whole = &trade.periods[0];
        assert_eq!(
            (whole.from.as_str(), whole.to.as_str()),
            ("2025-01", "2025-12")
        );
        assert!(!whole.partial);
        assert_eq!(whole.working_period_hint, "2025-12");
        let current = &trade.periods[1];
        assert_eq!(current.year, 2026);
        assert_eq!(
            (current.from.as_str(), current.to.as_str()),
            ("2026-01", "2026-09")
        );
        assert!(current.partial);
        assert_eq!(current.working_period_hint, "2026-09");
        assert!(
            current.label.contains("січень–вересень"),
            "{}",
            current.label
        );
        for code in [DEMO_PRODUCTION, DEMO_FOP3] {
            assert_eq!(by(code).years, vec![2025, 2026], "{code}");
            assert_eq!(by(code).periods[1].to, "2026-09", "{code}");
        }
        let retail = by(DEMO_TRADE_RETAIL);
        assert_eq!(retail.years, vec![2025]);
        assert_eq!(retail.periods.len(), 1);
    }

    #[test]
    fn every_template_opens_on_december_of_the_default_year() {
        let list = list(d("2027-01-15"), all_modules);
        assert_eq!(list.len(), 5);
        for t in &list {
            assert!(t.available, "{}", t.code);
            assert_eq!(t.reason, None);
            // January 2027: no finished month of 2027 yet, whole years only (the IT company
            // from 2026)
            let years = if t.code == DEMO_IT_DIIA {
                vec![2026]
            } else {
                vec![2025, 2026]
            };
            assert_eq!(t.years, years, "{}", t.code);
            assert_eq!(t.default_year, 2026);
            assert_eq!(t.working_period_hint.as_deref(), Some("2026-12"));
            assert!(t.periods.iter().all(|p| !p.partial), "{}", t.code);
        }
        let codes: Vec<&str> = list.iter().map(|t| t.code).collect();
        assert_eq!(
            codes,
            [
                DEMO_TRADE,
                DEMO_TRADE_RETAIL,
                DEMO_PRODUCTION,
                DEMO_FOP3,
                DEMO_IT_DIIA
            ]
        );
    }

    #[test]
    fn the_list_of_the_api_is_every_template_in_its_order() {
        let codes: Vec<&str> = TEMPLATES.iter().map(|t| t.code).collect();
        assert_eq!(codes, <DemoTemplate as engine::codes::CodeEnum>::CODES);
    }

    #[test]
    fn the_it_company_seeds_the_last_three_months_from_2026() {
        let it = find(DEMO_IT_DIIA).unwrap();
        // 8 November 2026: August–October of the current year, no whole year before 2026
        let today = d("2026-11-08");
        assert_eq!(template_years(it, today), vec![2026]);
        assert_eq!(template_default_year(it, today), 2026);
        assert_eq!(seeded_months(it, 2026, today), Ok(10));
        assert_eq!(first_month(it, 10), 8);
        let p = year_period(it, 2026, 10);
        assert_eq!((p.from.as_str(), p.to.as_str()), ("2026-08", "2026-10"));
        assert!(p.partial);
        assert_eq!(p.working_period_hint, "2026-10");
        assert!(p.label.contains("серпень–жовтень"), "{}", p.label);
        let err = seeded_months(it, 2025, today).unwrap_err();
        assert!(err.contains("з 2026 року"), "{err}");
        // A whole year: October–December, closed with the year.
        let p = year_period(it, 2026, 12);
        assert_eq!((p.from.as_str(), p.to.as_str()), ("2026-10", "2026-12"));
        assert!(!p.partial);
        assert!(p.label.contains("закриття року"), "{}", p.label);
        assert_eq!(template_years(it, d("2027-03-10")), vec![2026]);
        assert_eq!(template_default_year(it, d("2027-03-10")), 2026);
        // The current year needs three finished months.
        let april = d("2027-04-02");
        assert_eq!(template_years(it, april), vec![2026, 2027]);
        assert_eq!(seeded_months(it, 2027, april), Ok(3));
        assert_eq!(first_month(it, 3), 1);
        assert!(
            seeded_months(it, 2027, d("2027-03-10"))
                .unwrap_err()
                .contains("перші 3 місяці")
        );
        // The other templates seed the year from January.
        assert_eq!(first_month(find(DEMO_TRADE).unwrap(), 9), 1);
        let info = list(today, all_modules);
        let it = info.iter().find(|t| t.code == DEMO_IT_DIIA).unwrap();
        assert_eq!(it.default_year, 2026);
        assert_eq!(it.working_period_hint.as_deref(), Some("2026-10"));
    }

    #[test]
    fn a_template_without_its_modules_is_listed_as_not_available() {
        // Only the trading company has a module writing its parts.
        let list = list(d("2026-10-30"), |t| {
            if t.code == DEMO_TRADE {
                vec!["trade".to_string(), "cash".to_string()]
            } else {
                Vec::new()
            }
        });
        let by = |c: &str| list.iter().find(|t| t.code == c).unwrap();
        assert!(by(DEMO_TRADE).available);
        assert_eq!(by(DEMO_TRADE).modules, ["trade", "cash"]);
        let p = by(DEMO_PRODUCTION);
        assert!(!p.available);
        assert_eq!(
            p.reason.as_deref(),
            Some("Буде в наступній версії: не підключено модулі, що пишуть його частини")
        );
        assert!(p.modules.is_empty());
        assert!(!by(DEMO_FOP3).available);
    }

    #[test]
    fn serialized_as_the_contract_describes() {
        let list = list(d("2026-10-30"), all_modules);
        let v = serde_json::to_value(&list[0]).unwrap();
        assert_eq!(v["code"], "demo_trade");
        assert_eq!(v["workingPeriodHint"], "2025-12");
        assert_eq!(v["years"], serde_json::json!([2025, 2026]));
        assert_eq!(v["defaultYear"], 2025);
        assert_eq!(v["periods"][1]["workingPeriodHint"], "2026-09");
        assert_eq!(v["periods"][1]["partial"], true);
        assert!(v.get("reason").is_none());
        assert_eq!(v["orgName"], "ТОВ «Приклад Трейд»");
    }

    #[test]
    fn the_volume_base_runs_from_january_of_the_first_year_to_yesterday() {
        let list = list(d("2026-11-17"), all_modules);
        let by = |c: &str| list.iter().find(|t| t.code == c).unwrap();
        let trade = by(DEMO_TRADE).volume.as_ref().unwrap();
        assert_eq!(trade.from, "2025-01");
        assert_eq!(trade.through, "2026-11-16");
        assert_eq!(trade.working_period_hint, "2026-11");
        assert_eq!(trade.estimate.months, 23);
        assert_eq!(trade.estimate.documents, 640 * 23);
        assert!(!trade.image);
        assert!(
            trade.label.starts_with(
                "З січня 2025 року: 22 закриті місяці, листопад відкритий до 16.11.2026"
            ),
            "{}",
            trade.label
        );
        let it = by(DEMO_IT_DIIA).volume.as_ref().unwrap();
        assert_eq!((it.from.as_str(), it.estimate.months), ("2026-01", 11));
        // On the 1st of a month, the last month is whole and closed.
        let on_first = volume_offer(find(DEMO_TRADE).unwrap(), d("2026-11-01")).unwrap();
        assert_eq!(on_first.through, "2026-10");
        assert!(
            on_first.label.contains("22 закриті місяці;"),
            "{}",
            on_first.label
        );
        // The number agrees with «закритий місяць» (kernel::words): 1, 10, 21.
        for (today, closed) in [
            ("2026-02-01", "1 закритий місяць;"),
            ("2026-11-17", "10 закритих місяців,"),
        ] {
            let it = volume_offer(find(DEMO_IT_DIIA).unwrap(), d(today)).unwrap();
            assert!(it.label.contains(closed), "{today}: {}", it.label);
        }
        let trade_21 = volume_offer(find(DEMO_TRADE).unwrap(), d("2026-10-01")).unwrap();
        assert!(
            trade_21.label.contains("21 закритий місяць;"),
            "{}",
            trade_21.label
        );
        // The IT company is not offered before the first day of its calendar is behind.
        assert_eq!(
            volume_offer(find(DEMO_IT_DIIA).unwrap(), d("2026-01-01")),
            None
        );
        assert!(volume_offer(find(DEMO_IT_DIIA).unwrap(), d("2026-01-02")).is_some());
        let v = serde_json::to_value(&list[0]).unwrap();
        assert_eq!(v["volume"]["workingPeriodHint"], "2026-11");
        assert_eq!(v["volume"]["estimate"]["months"], 23);
    }

    #[test]
    fn the_story_of_a_volume_base() {
        let trade = find(DEMO_TRADE).unwrap();
        let it = find(DEMO_IT_DIIA).unwrap();
        let far = Cutoff::parse("2026-11-16").unwrap();
        assert_eq!(
            story_months(trade, far),
            StoryMonths {
                year: 2025,
                first: 1,
                through: 12
            }
        );
        assert_eq!(
            story_months(it, far),
            StoryMonths {
                year: 2026,
                first: 10,
                through: 11
            }
        );
        assert_eq!(
            story_months(trade, Cutoff::parse("2025-06").unwrap()).through,
            6
        );
        assert_eq!(volume_start(it).to_string(), "2026-01");
        assert_eq!(volume_start(trade).to_string(), "2025-01");
    }

    proptest::proptest! {
        #[test]
        fn offered_years_end_before_today(y in 2000i32..2100, m in 1u32..=12) {
            let today = NaiveDate::from_ymd_opt(y, m, 1).unwrap();
            let ys = years(today);
            proptest::prop_assert!(!ys.is_empty());
            proptest::prop_assert_eq!(*ys.last().unwrap(), default_year(today));
            if y > FIRST_YEAR {
                proptest::prop_assert!(ys.iter().all(|&x| x < y));
            }
            // Every offered year of every template seeds months that have already ended.
            for t in &TEMPLATES {
                for year in template_years(t, today) {
                    let to = seeded_months(t, year, today);
                    proptest::prop_assert!(to.is_ok(), "{} {year}", t.code);
                    if y > FIRST_YEAR {
                        let to = to.unwrap_or(12);
                        proptest::prop_assert!((year, to) < (y, m), "{} {year}-{to}", t.code);
                    }
                }
            }
        }
    }
}
