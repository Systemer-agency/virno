//! The share of the qualified income of a resident of Дія Сіті (Закон № 1667-IX,
//! zakon.rada.gov.ua/laws/show/1667-20):
//!
//! * п. 4 ч. 1 ст. 5 — the qualified income of the first three calendar months and of every
//!   following calendar year is «не менш як 90 відсотків» of the total income (parameter
//!   `payroll.diia_min_qualified_share`);
//! * п. 3 ч. 1 ст. 1 — «загальний дохід» is the net revenue from the sale of products (goods,
//!   works, services) and the other operating income in the form of royalties not included in the
//!   net revenue;
//! * п. 5 ч. 1 ст. 1 — «кваліфікований дохід» is the same net revenue and royalties «отриманих у
//!   результаті здійснення видів діяльності, передбачених частиною четвертою статті 5»; ч. 2 ст. 1
//!   takes the net revenue in the meaning of Закон № 996-XIV and the royalty in that of ПКУ
//!   (пп. 14.1.225).
//!
//! From the books: the net revenue is the turnover of 70 by the subconto «Номенклатура», without
//! the closing to 79 (701–703 credit less the debit, that is VAT and excise, and 704); this is the
//! line 2000 of the form 2. The royalties are the credit turnover of 719 less the debit, by the
//! income items marked as royalties. The kind of activity is data: the field [`ACTIVITY_FIELD`] of
//! the item and of the income item. It is that of the subject of the sale, so it belongs to the
//! item; a sale line without it is not qualified and is named in a notice. Not counted at all are
//! the other operating income (71x except royalties), the financial and other income (72x–74x) and
//! the exchange differences (714).

use std::collections::BTreeMap;

use crate::payroll::model::norms as keys;
use chrono::NaiveDate;
use engine::gl::{CorrDetailRow, CorrQuery};
use engine::prelude::*;
use engine::typed::{CatalogFields, TypedRow};
use kernel::{Exact, Percent, Rounding, Share};

/// The field of the item and of the income item «Дія Сіті: вид діяльності» (ч. 4 ст. 5 Закону
/// № 1667-IX), added by the extensions of the area ([`DiiaActivityOfItem`],
/// [`DiiaActivityOfIncomeItem`]).
pub const ACTIVITY_FIELD: &str = DiiaActivityOfItem::F.diia_activity.name();
/// The value «not a kind of activity of ч. 4 ст. 5».
pub const NOT_QUALIFIED: &str = "NOT_QUALIFIED";
/// The legislation norm for the minimum share (п. 4 ч. 1 ст. 5), as a fraction: 0,9.
pub const MIN_SHARE_NORM: &str = keys::DIIA_MIN_QUALIFIED_SHARE.code();

/// The kinds of activity of ч. 4 ст. 5 Закону № 1667-IX (п. 1–12) and «не кваліфікований».
pub const DIIA_ACTIVITIES: &[(&str, &str)] = &[
    (
        "IT_PROGRAMMING",
        "п. 1: комп'ютерне програмування, консультування з питань інформатизації, керування комп'ютерним устаткованням",
    ),
    (
        "SOFTWARE_PUBLISHING",
        "п. 2: видання комп'ютерних ігор та іншого програмного забезпечення, надання майнових прав на нього",
    ),
    (
        "ONLINE_SOFTWARE",
        "п. 3: надання програмних продуктів, зокрема ігор, у режимі «онлайн»",
    ),
    (
        "IT_EDUCATION",
        "п. 4: освітня діяльність у галузі інформаційних технологій",
    ),
    (
        "DATA_PROCESSING",
        "п. 5: оброблення даних (крім надання інфраструктури для оброблення даних)",
    ),
    (
        "RESEARCH",
        "п. 6: дослідження та експериментальні розробки у сфері природничих і технічних наук",
    ),
    (
        "SOFTWARE_MARKETING",
        "п. 7: маркетингові кампанії й рекламні послуги з використанням програмного забезпечення",
    ),
    (
        "ESPORTS",
        "п. 8: організація кіберспортивних змагань, кіберспортивні команди й центри",
    ),
    (
        "VIRTUAL_ASSETS",
        "п. 9: послуги, пов'язані з обігом віртуальних активів",
    ),
    ("CYBERSECURITY", "п. 10: забезпечення кібербезпеки"),
    (
        "ROBOTICS",
        "п. 11: проєктування, дослідження, тестування технологій і пристроїв робототехніки",
    ),
    (
        "CMU_OTHER",
        "п. 12: інші види діяльності, визначені Кабінетом Міністрів України",
    ),
    (
        NOT_QUALIFIED,
        "Не кваліфікований (не вид діяльності ч. 4 ст. 5)",
    ),
];

/// The label of a kind of activity, or `None` for an unknown code.
pub fn activity_label(code: &str) -> Option<&'static str> {
    DIIA_ACTIVITIES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, l)| *l)
}

/// Whether a kind of activity is qualified (one of ч. 4 ст. 5).
pub fn is_qualified(code: &str) -> bool {
    code != NOT_QUALIFIED && activity_label(code).is_some()
}

/// The field [`ACTIVITY_FIELD`] of the core items (the subject of a sale; the extension
/// `crate::payroll::extensions::item`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
#[fields(classified)]
pub struct DiiaActivityOfItem {
    // protected: only the reports on the share of qualified income read it (`qualified_share` —
    // «Частка кваліфікованого доходу», the annual report for Мінцифри and its print) and the
    // warnings of the card. No posting and no payroll tax reads it (the `card_classes::` test with
    // the field filled on every item shows no difference).
    #[field(
        protected,
        label = "Дія Сіті: вид діяльності",
        ctor = enumeration(DIIA_ACTIVITIES),
        hint = "Для резидента Дія Сіті: чи дохід від реалізації — кваліфікований (ч. 4 ст. 5 Закону № 1667-IX); частка кваліфікованого доходу — не менше 90 % (п. 4 ч. 1 ст. 5)",
        facet = "Податки"
    )]
    pub diia_activity: Option<String>,
}

/// The field [`ACTIVITY_FIELD`] of the core income items (a royalty on 719; the extension
/// `crate::payroll::extensions::income_item`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct DiiaActivityOfIncomeItem {
    #[field(
        label = "Дія Сіті: роялті від виду діяльності",
        ctor = enumeration(DIIA_ACTIVITIES),
        hint = "Лише для статті роялті (пп. 14.1.225 ПКУ) на 719: роялті входить у загальний дохід резидента Дія Сіті, а якщо вид діяльності — з ч. 4 ст. 5 Закону № 1667-IX, то і в кваліфікований (ст. 1 ч. 1 п. 3, 5). Порожньо — стаття не роялті"
    )]
    pub diia_activity: Option<String>,
}

/// The income of one kind of activity (or of the lines without a kind).
#[derive(Debug, Clone, PartialEq)]
pub struct ActivityIncome {
    /// The code from [`DIIA_ACTIVITIES`], or `None` for the items without the field.
    pub activity: Option<String>,
    /// The net revenue (70x without VAT and the closing to 79).
    pub revenue: Amount,
    /// The royalties on 719.
    pub royalty: Amount,
}

impl ActivityIncome {
    pub fn total(&self) -> Amount {
        self.revenue + self.royalty
    }

    pub fn qualified(&self) -> bool {
        self.activity.as_deref().is_some_and(is_qualified)
    }

    pub fn label(&self) -> String {
        match &self.activity {
            // saturate: an optional value that was not entered means none (0 / empty), as the form
            // shows it
            Some(code) => activity_label(code).unwrap_or(code).to_string(),
            None => "Вид діяльності не вказано (вважається не кваліфікованим)".into(),
        }
    }
}

/// The share of the qualified income of a period.
#[derive(Debug, Clone, PartialEq)]
pub struct QualifiedShare {
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// By kind of activity in the order of [`DIIA_ACTIVITIES`], the lines without a kind last.
    pub lines: Vec<ActivityIncome>,
    pub qualified: Amount,
    pub total: Amount,
    /// The share in percent, rounded to hundredths (the report form has «___,__ відсотків»), or
    /// `None` if there is no total income.
    pub share: Option<Percent>,
    /// The minimum share (90 %, `payroll.diia_min_qualified_share`).
    pub min_share: Share,
    /// `None` if there is no total income.
    pub ok: Option<bool>,
    /// The items sold without the kind of activity.
    pub unmarked: Vec<String>,
}

/// The share of the qualified income of an organization from `from` to `to`.
pub fn qualified_share(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<QualifiedShare> {
    let mut by_kind: BTreeMap<Option<String>, ActivityIncome> = BTreeMap::new();
    let mut unmarked: Vec<String> = Vec::new();
    let mut kinds: BTreeMap<Option<Id>, Option<String>> = BTreeMap::new();
    let mut kind_of = |id: Option<Id>, unmarked: &mut Vec<String>| -> Result<Option<String>> {
        if let Some(k) = kinds.get(&id) {
            return Ok(k.clone());
        }
        let item = match id {
            Some(id) => ctx.catalog_item_opt(&id)?,
            None => None,
        };
        let code = item
            .as_ref()
            .map(|i| i.data.text_at(DiiaActivityOfItem::F.diia_activity))
            .transpose()?
            .filter(|c| !c.is_empty());
        if code.is_none() {
            unmarked.push(
                item.map(|i| i.name)
                    // saturate: text for the user: a missing value shows as empty text
                    .unwrap_or_else(|| "рядки без номенклатури".into()),
            );
        }
        kinds.insert(id, code.clone());
        Ok(code)
    };
    let revenue = |r: &CorrDetailRow| {
        if r.corr.starts_with(engine::acc::FINANCIAL_RESULTS.code()) {
            Amount::ZERO
        } else {
            r.cr - r.dr
        }
    };
    if ctx.account(engine::acc::SALES_REVENUE.code())?.is_some() {
        for r in ctx.corr_turnovers_by_subconto(
            org,
            &CorrQuery::new(engine::acc::SALES_REVENUE.code(), from, to).by_subconto(1),
        )? {
            let v = revenue(&r);
            if v.is_zero() {
                continue;
            }
            let item = engine::stored_id(r.sub[0].as_deref(), "аналітика рахунку доходу проводки")?;
            let kind = kind_of(item, &mut unmarked)?;
            by_kind
                .entry(kind.clone())
                .or_insert_with(|| ActivityIncome {
                    activity: kind,
                    revenue: Amount::ZERO,
                    royalty: Amount::ZERO,
                })
                .revenue += v;
        }
    }
    if ctx
        .account(engine::acc::OTHER_OPERATING_INCOME_ITEMS.code())?
        .is_some()
    {
        for r in ctx.corr_turnovers_by_subconto(
            org,
            &CorrQuery::new(engine::acc::OTHER_OPERATING_INCOME_ITEMS.code(), from, to)
                .by_subconto(1),
        )? {
            let v = revenue(&r);
            let what = "аналітика рахунку доходу проводки";
            let Some(item) = engine::stored_id(r.sub[0].as_deref(), what)? else {
                continue;
            };
            // An income item without the field is not a royalty.
            let Some(kind) = ctx
                .catalog_item_opt(&item)?
                .map(|i| i.data.text_at(DiiaActivityOfIncomeItem::F.diia_activity))
                .transpose()?
                .filter(|c| !c.is_empty())
            else {
                continue;
            };
            if v.is_zero() {
                continue;
            }
            by_kind
                .entry(Some(kind.clone()))
                .or_insert_with(|| ActivityIncome {
                    activity: Some(kind),
                    revenue: Amount::ZERO,
                    royalty: Amount::ZERO,
                })
                .royalty += v;
        }
    }
    let order = |k: &Option<String>| -> usize {
        k.as_deref()
            .and_then(|c| DIIA_ACTIVITIES.iter().position(|(x, _)| *x == c))
            // saturate: an optional value that was not entered means none (0 / empty), as the form
            // shows it
            .unwrap_or(DIIA_ACTIVITIES.len())
    };
    let mut lines: Vec<ActivityIncome> = by_kind.into_values().collect();
    lines.sort_by_key(|l| order(&l.activity));
    let total: Amount = lines.iter().map(ActivityIncome::total).sum();
    let qualified: Amount = lines
        .iter()
        .filter(|l| l.qualified())
        .map(ActivityIncome::total)
        .sum();
    // Before 01.01.2022 there is no regime of Дія Сіті: the norm is not in force.
    let min_share = keys::DIIA_MIN_QUALIFIED_SHARE
        .on(ctx, from)?
        .ok_or_else(|| Error::business(keys::DIIA_BEFORE_2022))?;
    // The percent to the hundredths, a half away from zero (the form: «___,__ відсотків»).
    let share = total.is_positive().then(|| {
        Percent::new(
            Rounding::Kopeck
                .apply(qualified.decimal() * Percent::HUNDRED.value() / total.decimal()),
        )
    });
    // The requirement is compared on the exact share, the rounding is of the form only.
    let ok = total
        .is_positive()
        .then(|| qualified.exact() >= total.exact() * Exact::new(min_share.value()));
    unmarked.sort();
    unmarked.dedup();
    Ok(QualifiedShare {
        from,
        to,
        lines,
        qualified,
        total,
        share,
        min_share,
        ok,
        unmarked,
    })
}
