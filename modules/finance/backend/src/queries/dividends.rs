//! Dividend queries: the ПДФО and military levy rates on a date ([`rates`]), the пп. 170.5.5 ПКУ
//! exemption ([`exemption_170_5_5`]), the dividends accrued by documents and their payments
//! ([`portions`]), and the 4ДФ rows of individual participants ([`person_income_rows`], the port
//! «Доходи фізичних осіб»).

use engine::acc;
use std::collections::BTreeMap;

use chrono::Datelike;
use engine::core_catalogs::{CounterpartyData, CounterpartyKind};
use engine::norms::Norm;
use engine::notice::Notice;
use engine::ports::{DividendPayment, DividendProfit, PersonIncomeRow, ProfitPeriod};
use engine::prelude::*;
use engine::typed::{FieldSet, Kind};
use kernel::{Percent, Year};

use crate::documents::dividends_accrual::{
    DividendsAccrual, DividendsHeader, DividendsHeaderDraft, DividendsTables,
};
use crate::domain::dividends::{
    FULL_YEARS_IN_SPECIAL_STATUS, Line, Pay, Portion, allocate, exemption_years,
};
use crate::rules::notices::FinanceNotice;

/// Code of the document «Нарахування дивідендів».
pub const DIVIDENDS_DOC: &str = DividendsAccrual::CODE;

/// Norm of the legislation: ПДФО from the dividends of a payer of the profit tax (пп. 167.5.2 ПКУ).
pub const PDFO_RATE_NORM: &str = "finance.dividends_pdfo_rate";
/// Norm of the legislation: ПДФО from the dividends of a non-payer of the profit tax (пп. 167.5.4).
pub const PDFO_RATE_NON_PAYER_NORM: &str = "finance.dividends_pdfo_rate_non_payer";
/// The account of the dividends accrued (Інструкція № 291 субрах. 671).
pub const DIVIDENDS_ACCOUNT: &str = engine::acc::DIVIDENDS_PAYABLE.code();
/// The money accounts (a payment of dividends Дт 671 Кт 30 / 31 / 33).
const MONEY: &[&str] = &[
    acc::CASH.code(),
    acc::BANK_ACCOUNTS.code(),
    acc::OTHER_FUNDS.code(),
];

/// Whether a counterparty kind is an individual, whose dividends have ПДФО and the military levy
/// withheld (пп. 170.5.2 ПКУ). A ФОП receives dividends as an individual, not as business income
/// (пп. 14.1.36 ПКУ: a share of the profit is not income of the business activity).
pub fn is_individual(kind: CounterpartyKind) -> bool {
    kind.is_natural_person()
}

/// The kind of a counterparty card. The card requires it (`CounterpartyData::kind`): a blank kind
/// is an error naming the card, not a default of legal entity, because the tax on dividends depends
/// on it (пп. 170.5.2 ПКУ).
pub fn kind_of_card(item: &CatalogItem) -> Result<CounterpartyKind> {
    engine::typed::TypedRow::read(&item.data, CounterpartyData::F.kind)?.ok_or_else(|| {
        Error::field(
            CounterpartyData::F.kind.name(),
            format!(
                "У картці контрагента «{}» не вказано вид контрагента",
                item.name
            ),
        )
    })
}

/// The tax rates for an individual participant on a date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rates {
    pub pdfo: Percent,
    pub military_levy: Percent,
}

impl Rates {
    /// No withholding (a legal entity, пп. 170.5.5 ПКУ).
    pub const NONE: Rates = Rates {
        pdfo: Percent::ZERO,
        military_levy: Percent::ZERO,
    };
}

/// The norm kind for a rate stored as a fraction (`0.05` is 5 %), the same as the core rates use.
const RATE_KIND: engine::norms::NormKind = engine::norms::keys::MILITARY_LEVY_RATE.def().kind;

/// The ПДФО rate on dividends from a payer of the profit tax, stored as a fraction (`0.05` is 5 %;
/// пп. 167.5.2 ПКУ). A norm of this module, with versions in `norms/finance.yaml`.
const PDFO_RATE: Norm<Percent> = Norm::rate(engine::norms::keys::def(
    PDFO_RATE_NORM,
    "Ставка ПДФО з дивідендів платника податку на прибуток",
    RATE_KIND,
    None,
));

/// The rate of ПДФО from the dividends of a non-payer of the profit tax (пп. 167.5.4 ПКУ).
const PDFO_RATE_NON_PAYER: Norm<Percent> = Norm::rate(engine::norms::keys::def(
    PDFO_RATE_NON_PAYER_NORM,
    "Ставка ПДФО з дивідендів неплатника податку на прибуток",
    RATE_KIND,
    None,
));

/// The rates on `date`. Under пп. 170.5.5 ПКУ (`exempt`) there are none. Otherwise ПДФО is 5 % on
/// dividends from a payer of the profit tax (пп. 167.5.2 ПКУ; a resident of Дія Сіті on the special
/// conditions is one: п. 136.5 «податок на виведений капітал є частиною податку на прибуток») and 9
/// % from a non-payer (пп. 167.5.4, a single tax payer); the military levy is 5 % (пп. 1.3 п. 16¹
/// підрозд. 10 розд. XX). The rates are dated norms (`norms/finance.yaml`: for a non-payer 20 % in
/// 2015, 18 % in 2016, 9 % from 01.01.2017). A date without a version is the error «Норму «…» на …
/// не задано», never a zero rate that withholds nothing.
pub fn rates(ctx: &dyn engine::BoundedReads, org: &Id, date: Date, exempt: bool) -> Result<Rates> {
    if exempt {
        return Ok(Rates::NONE);
    }
    let profit_payer = ctx.tax_profile(org, date)?.tax_system.is_general();
    let pdfo_norm = if profit_payer {
        PDFO_RATE
    } else {
        PDFO_RATE_NON_PAYER
    };
    // The military levy exists from 03.08.2014 (п. 16¹ підрозд. 10 розд. XX ПКУ, Закон № 1621-VII);
    // before that date the norm is not in force, so there is no levy.
    let military_levy = match engine::norms::keys::MILITARY_LEVY_RATE.on(ctx, date)? {
        Some(rate) => rate,
        None => Percent::ZERO,
    };
    Ok(Rates {
        pdfo: pdfo_norm.on(ctx, date)?,
        military_levy,
    })
}

/// Whether the organization is a resident of Дія Сіті on the special conditions (the tax on
/// withdrawn capital) on `date` (`TaxRegime::special_resident`). It is not in the quarter after the
/// loss of the status is recorded: the emitter «є резидентом» no longer (пп. 170.5.5 ПКУ, ч. 3
/// ст. 4 Закону № 1667-IX).
pub fn special_on(ctx: &dyn engine::BoundedReads, org: &Id, date: Date) -> Result<bool> {
    Ok(ctx.tax_regime(org, date)?.special_resident())
}

/// The first day of the uninterrupted period of special conditions in force on `date` (the date of
/// the record that turned them on); `None` if the organization is not on the special conditions on
/// `date`.
pub fn special_since(ctx: &dyn engine::BoundedReads, org: &Id, date: Date) -> Result<Option<Date>> {
    let mut history: Vec<Date> = ctx
        .diia_city_history(org)?
        .into_iter()
        .map(|(from, _)| from)
        .filter(|from| *from <= date)
        .collect();
    history.sort();
    let mut since = None;
    for from in history {
        if special_on(ctx, org, from)? {
            since.get_or_insert(from);
        } else {
            since = None;
        }
    }
    if !special_on(ctx, org, date)? {
        return Ok(None);
    }
    Ok(since)
}

/// The calendar year `y` being checked. It is either a year before an accrual's year (a date the
/// engine accepts) or the year of a profit period (2000–2100), so it is always within [`Year`].
fn calendar_year(y: i32) -> Result<Year> {
    Year::new(y).map_err(|e| Error::internal(e.to_string()))
}

/// Explains, for the document's texts, why year `y` is not a full calendar year on the special
/// conditions: «не була» if the period in force on `date` starts after the year, «не повний рік» if
/// it starts within the year. Includes the start date.
fn not_special_year_text(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    y: i32,
    date: Date,
) -> Result<String> {
    let last = calendar_year(y)?.last_day();
    Ok(match special_since(ctx, org, date)? {
        Some(s) if s > last => format!(
            "у {y} році організація не була платником податку на особливих умовах (особливі умови — з {})",
            kernel::format_date_ua(s)
        ),
        Some(s) => format!(
            "{y} рік — не повний календарний рік у статусі платника податку на особливих умовах (особливі умови — з {})",
            kernel::format_date_ua(s)
        ),
        None => format!(
            "{y} рік — не повний календарний рік у статусі платника податку на особливих умовах"
        ),
    })
}

/// Whether the organization is a payer on the special conditions for the whole calendar year `y`:
/// on 1 January and at every status record dated within the year.
pub fn special_all_year(ctx: &dyn engine::BoundedReads, org: &Id, y: i32) -> Result<bool> {
    let year = calendar_year(y)?;
    let (first, last) = (year.first_day(), year.last_day());
    if !special_on(ctx, org, first)? {
        return Ok(false);
    }
    for (from, _) in ctx.diia_city_history(org)? {
        if first < from && from <= last && !special_on(ctx, org, from)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The result of the пп. 170.5.5 ПКУ check for an accrual date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exemption {
    pub applies: bool,
    /// Why (Ukrainian), for the hint of the document and the print form.
    pub reason: String,
}

/// Пп. 170.5.5 ПКУ (Закон № 1946-IX): «Не включаються до розрахунку загального місячного (річного)
/// оподатковуваного доходу платника податку дивіденди, які нараховуються на його користь емітентом
/// корпоративних прав, який є резидентом Дія Сіті — платником податку на особливих умовах, за умови
/// що таким резидентом … не здійснювалася виплата дивідендів … протягом двох календарних років
/// поспіль». The military levy is then not due either (пп. 1.7 п. 16¹ підрозд. 10 розд. XX: income
/// not included in taxable income; 170.5.5 is not among the exceptions). The two years are those
/// before the accrual year, counted as full calendar years in the status of a payer on the special
/// conditions ([`FULL_YEARS_IN_SPECIAL_STATUS`]). A payment of dividends during them (Дт 671 Кт 30
/// / 31 / 33 in the books) disqualifies the exemption. Payments made before the program kept the
/// books are unknown, so the document has the option «застосувати / не застосовувати».
pub fn exemption_170_5_5(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    date: Date,
) -> Result<Exemption> {
    match exemption_by_status(ctx, org, date)? {
        StatusCheck::Decided(e) => Ok(e),
        StatusCheck::Payments { y1, y2 } => exemption_by_payments(ctx, org, y1, y2),
    }
}

/// What the organization's status alone says about пп. 170.5.5 ПКУ, from its dated records (keyed
/// reads): either the answer, or the two years whose dividend payments decide it.
pub enum StatusCheck {
    Decided(Exemption),
    Payments { y1: i32, y2: i32 },
}

/// [`exemption_170_5_5`] up to the payments of the two years.
pub fn exemption_by_status(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    date: Date,
) -> Result<StatusCheck> {
    let no = |reason: String| {
        Ok(StatusCheck::Decided(Exemption {
            applies: false,
            reason,
        }))
    };
    if !special_on(ctx, org, date)? {
        return no(format!(
            "на {} організація не є резидентом Дія Сіті на особливих умовах оподаткування",
            kernel::format_date_ua(date)
        ));
    }
    let (y1, y2) = exemption_years(date.year());
    if FULL_YEARS_IN_SPECIAL_STATUS {
        for y in [y1, y2] {
            if !special_all_year(ctx, org, y)? {
                return no(format!(
                    "{}: пп. 170.5.5 ПКУ вимагає двох повних календарних років поспіль ({y1} і {y2}) на особливих умовах без виплати дивідендів — ПДФО і військовий збір утримуються",
                    not_special_year_text(ctx, org, y, date)?
                ));
            }
        }
    }
    Ok(StatusCheck::Payments { y1, y2 })
}

/// The part of [`exemption_170_5_5`] the payments of the years `y1`, `y2` decide.
fn exemption_by_payments(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    y1: i32,
    y2: i32,
) -> Result<Exemption> {
    let from = calendar_year(y1)?.first_day();
    let to = calendar_year(y2)?.last_day();
    if let Some(p) = paid_between(ctx, org, from, to)? {
        return Ok(Exemption {
            applies: false,
            reason: format!(
                "{} виплачено дивіденди: протягом {y1}–{y2} років виплати були",
                kernel::format_date_ua(p)
            ),
        });
    }
    Ok(Exemption {
        applies: true,
        reason: format!(
            "протягом {y1} і {y2} років (повних календарних років на особливих умовах) дивіденди не виплачувалися — пп. 170.5.5 ПКУ: ПДФО і військовий збір не утримуються"
        ),
    })
}

/// The date of the first payment of dividends (Дт 671 Кт 30 / 31 / 33) dated `from..=to`.
fn paid_between(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<Option<Date>> {
    // Reads the years' 671 entries through the index by account and date (the accrual form shows
    // the exemption).
    let chart = ctx.chart()?;
    Ok(ctx
        .account_entries(org, DIVIDENDS_ACCOUNT, from, to, None)?
        .iter()
        .filter(|e| is_payment(&chart, &e.entry))
        .map(|e| e.moment.date)
        .min())
}

/// Whether the entry pays dividends: Дт the dividends payable, Кт money.
fn is_payment(chart: &Chart, g: &GlEntry) -> bool {
    chart.is_under(&g.dr, DIVIDENDS_ACCOUNT) && MONEY.iter().any(|m| chart.is_under(&g.cr, m))
}

/// Whether the document `payment` of `org` pays dividends, judged by its own entries (read by its
/// key).
pub fn pays(
    ctx: &dyn engine::BoundedReads,
    org: engine::typed::Ref<engine::kinds::Organization>,
    payment: &Id,
) -> Result<bool> {
    let org = org.id();
    let chart = ctx.chart()?;
    Ok(ctx
        .recorder_entries(payment)?
        .iter()
        .any(|e| e.org == org && is_payment(&chart, &e.entry)))
}

/// The payments of dividends of `org` dated up to `to` (from `from`, when given), in date order.
fn payments(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    from: Option<Date>,
    to: Date,
) -> Result<Vec<Pay>> {
    let chart = ctx.chart()?;
    let mut out = Vec::new();
    for e in ctx.gl_entries(&EntryQuery {
        org: Some(*org),
        from,
        to: Some(to),
        dr: Some(DIVIDENDS_ACCOUNT.to_string()),
        ..Default::default()
    })? {
        let g = &e.entry;
        if !is_payment(&chart, g) {
            continue;
        }
        out.push(Pay {
            payment: e.recorder_id,
            date: e.moment.date,
            counterparty: g.dr_sub[0].clone().filter(|s| !s.is_empty()),
            net: g.amount,
        });
    }
    out.sort_by_key(|p| p.date);
    Ok(out)
}

/// The accrued dividends of the posted documents «Нарахування дивідендів» of `org` dated up to
/// `to`, a line per participant.
fn lines(ctx: &dyn PostingReads, org: &Id, to: Date) -> Result<Vec<Line>> {
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![DividendsAccrual::CODE.to_string()]),
        to: Some(to),
        status: Some(DocStatus::Posted),
        ascending: true,
        ..Default::default()
    })?;
    let mut out = Vec::new();
    for d in docs {
        for r in d.table_draft(DividendsTables::F.participants).strict()? {
            let Some(cp) = r.counterparty else {
                continue;
            };
            let Some(amount) = r.amount.filter(|a| a.is_positive()) else {
                continue;
            };
            out.push(Line {
                doc: d.id,
                date: d.date,
                counterparty: cp.id().to_string(),
                amount,
                // saturate: a blank PDFO in a posted row means none was withheld
                pdfo: r.pdfo.unwrap_or_default(),
                // saturate: a blank military levy in a posted row means none was withheld
                military_levy: r.military_levy.unwrap_or_default(),
            });
        }
    }
    Ok(out)
}

/// The analytics of the register that names a participant, for the message of a damaged row.
const PARTICIPANT: &str = "учасник розрахунків за дивідендами";

/// The participants of the posted decisions dated up to `to` (the port `DividendPayments`).
pub fn decision_rows(
    ctx: &dyn PostingReads,
    org: &Id,
    to: Date,
) -> Result<Vec<engine::ports::DividendDecisionRow>> {
    let mut out = Vec::new();
    for l in lines(ctx, org, to)? {
        let Some(counterparty) = engine::stored_id(Some(&l.counterparty), PARTICIPANT)? else {
            continue;
        };
        out.push(engine::ports::DividendDecisionRow {
            decision: l.doc,
            date: l.date,
            counterparty,
            amount: l.amount,
        });
    }
    Ok(out)
}

/// The parts of the payments dated up to `to` and the decisions they settle.
pub fn portions(ctx: &dyn PostingReads, org: &Id, to: Date) -> Result<Vec<Portion>> {
    Ok(allocate(
        &lines(ctx, org, to)?,
        &payments(ctx, org, None, to)?,
    ))
}

/// The dividends paid dated `from..=to`, by payment and participant (the port
/// `DividendPayments`).
pub fn dividend_payments(
    ctx: &dyn PostingReads,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<Vec<DividendPayment>> {
    // Groups by decision too, because the tax on withdrawn capital follows the profit the decision
    // distributes (п. 60 підрозд. 4 розд. XX ПКУ). Keeps the order of posting (the ledger: date,
    // then posting sequence), never the order of ids, because the running total of п. 60 follows
    // it.
    let mut out: Vec<DividendPayment> = Vec::new();
    for p in portions(ctx, org, to)? {
        if p.date < from {
            continue;
        }
        let what = "аналітика «Учасник» проводки";
        let counterparty = engine::stored_id(p.counterparty.as_deref(), what)?;
        let at = out.iter().position(|e| {
            (e.date, e.payment, e.counterparty, e.decision)
                == (p.date, p.payment, counterparty, p.doc)
        });
        let e = match at {
            Some(i) => &mut out[i],
            None => {
                out.push(DividendPayment {
                    payment: p.payment,
                    date: p.date,
                    counterparty,
                    decision: p.doc,
                    net: Amount::ZERO,
                    gross: Amount::ZERO,
                });
                let last = out.len() - 1;
                &mut out[last]
            }
        };
        e.net += p.net;
        e.gross += p.gross;
    }
    Ok(out)
}

/// The annex 4ДФ rows of individual participants for a month: dividends accrued by the month's
/// documents (графи 3а, 4а, 5а) and paid in the month (графи 3, 4, 5), under ознака доходу 109
/// (дод. 2 Порядку № 4, «Дохід у вигляді дивідендів …», ПКУ пп. 164.2.8). By ДПС practice this also
/// applies to dividends exempt under пп. 170.5.5.
pub fn person_income_rows(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
) -> Result<Vec<PersonIncomeRow>> {
    let mut rows: BTreeMap<String, PersonIncomeRow> = BTreeMap::new();
    let mut kinds: BTreeMap<String, Option<(bool, String, Id)>> = BTreeMap::new();
    let mut person = |cp: &str| -> Result<Option<(bool, String, Id)>> {
        if let Some(v) = kinds.get(cp) {
            return Ok(v.clone());
        }
        let v = match engine::stored_id(Some(cp), PARTICIPANT)? {
            Some(id) => match ctx.catalog_item_opt(&id)? {
                Some(c) => Some((
                    is_individual(kind_of_card(&c)?),
                    c.data_draft::<CounterpartyData>()
                        .strict()?
                        .edrpou
                        // saturate: an individual without a РНОКПП gets a blank one; the document
                        // check reports it
                        .unwrap_or_default(),
                    id,
                )),
                None => None,
            },
            None => None,
        };
        kinds.insert(cp.to_string(), v.clone());
        Ok(v)
    };
    for l in lines(ctx, org, period.last_day())? {
        if !period.contains(l.date) {
            continue;
        }
        let Some((true, rnokpp, id)) = person(&l.counterparty)? else {
            continue;
        };
        let r = income_row(&mut rows, &l.counterparty, id, rnokpp);
        r.accrued += l.amount;
        r.pdfo_accrued += l.pdfo;
        r.ml_accrued += l.military_levy;
        r.document.get_or_insert(l.doc);
    }
    for p in portions(ctx, org, period.last_day())? {
        if !period.contains(p.date) || p.doc.is_none() {
            continue;
        }
        let Some(cp) = &p.counterparty else { continue };
        let Some((true, rnokpp, id)) = person(cp)? else {
            continue;
        };
        let r = income_row(&mut rows, cp, id, rnokpp);
        r.paid += p.gross;
        r.pdfo_paid += p.pdfo;
        r.ml_paid += p.military_levy;
        if r.document.is_none() {
            r.document = p.doc;
        }
    }
    Ok(rows.into_values().collect())
}

/// The 4ДФ row of a participant, created empty.
fn income_row<'r>(
    rows: &'r mut BTreeMap<String, PersonIncomeRow>,
    cp: &str,
    id: Id,
    rnokpp: String,
) -> &'r mut PersonIncomeRow {
    rows.entry(cp.to_string())
        .or_insert_with(|| PersonIncomeRow {
            counterparty: id,
            rnokpp,
            income_code: "109".into(),
            accrued: Amount::ZERO,
            paid: Amount::ZERO,
            pdfo_accrued: Amount::ZERO,
            pdfo_paid: Amount::ZERO,
            ml_accrued: Amount::ZERO,
            ml_paid: Amount::ZERO,
            document: None,
        })
}

/// The dividends from the year's profit that a decision states were paid outside the program.
fn paid_outside(h: &DividendsHeaderDraft) -> Amount {
    // saturate: a blank field means nothing was paid outside the program (the field is optional)
    h.profit_paid_outside.unwrap_or_default()
}

/// The posted decisions «Нарахування дивідендів» of `org`, in date order.
fn decisions(ctx: &dyn engine::PostingReads, org: &Id) -> Result<Vec<Document>> {
    ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![DividendsAccrual::CODE.to_string()]),
        status: Some(DocStatus::Posted),
        ascending: true,
        ..Default::default()
    })
}

/// What the posted decisions say of the profit they distribute (the port `DividendPayments`).
pub fn profits(ctx: &dyn engine::PostingReads, org: &Id) -> Result<Vec<DividendProfit>> {
    let mut out = Vec::new();
    for d in decisions(ctx, org)? {
        let h = DividendsHeader::read_draft(&d.header).strict()?;
        let amount = d
            .table_draft(DividendsTables::F.participants)
            .strict()?
            .iter()
            .filter_map(|r| r.amount)
            .sum();
        out.push(DividendProfit {
            decision: d.id,
            date: d.date,
            period: h.profit_period,
            object: h.profit_object,
            paid_outside: paid_outside(&h),
            before_transition: h.profit_before_transition,
            amount,
        });
    }
    Ok(out)
}

/// The other posted decisions on the profit of `period` (not the decision `this`).
fn same_period(
    ctx: &dyn engine::BoundedReads,
    this: &Document,
    period: ProfitPeriod,
) -> Result<Vec<(Document, DividendsHeaderDraft)>> {
    // A decision on the profit of a year is taken within that year (interim dividends) or later, so
    // this reads the posted decisions dated from its first day on, through the period index of
    // documents (the form fills fields from them).
    let from = period.year().first_day();
    let mut out = Vec::new();
    for d in ctx.documents_of_period(
        &this.org,
        DividendsAccrual::CODE,
        from,
        kernel::dates::OPEN_END,
    )? {
        if d.id == this.id {
            continue;
        }
        let h = DividendsHeader::read_draft(&d.header).strict()?;
        if h.profit_period == Some(period) {
            out.push((d, h));
        }
    }
    Ok(out)
}

/// The year's object of taxation and the dividends paid outside the program, as stated by the other
/// decisions on the profit of `period` (from the first that has the object), for a decision that
/// leaves them blank.
pub fn same_profit_facts(
    ctx: &dyn engine::BoundedReads,
    this: &Document,
    period: ProfitPeriod,
) -> Result<Option<(Amount, Amount)>> {
    Ok(same_period(ctx, this, period)?
        .into_iter()
        .find_map(|(_, h)| h.profit_object.map(|o| (o, paid_outside(&h)))))
}

/// ПКУ абз. 2 п. 60 підрозд. 4 розд. XX: the object of taxation of a year is a single figure of its
/// return (line 04) and reduces the base once for all decisions on that year's profit; the
/// dividends of that profit paid outside the program are also a fact of the year. A decision
/// stating a different object (or different dividends paid outside) from a posted decision on the
/// same year's profit is rejected with field errors.
pub fn profit_facts_conflicts(
    ctx: &dyn PostingReads,
    doc: &Document,
    h: &DividendsHeaderDraft,
) -> Result<Vec<FieldError>> {
    let Some(period) = h.profit_period else {
        return Ok(Vec::new());
    };
    let f = DividendsHeader::F;
    let mut out = Vec::new();
    for (other, o) in same_period(ctx, doc, period)? {
        let at = format!(
            "у рішенні {} від {}",
            other.number,
            kernel::format_date_ua(other.date)
        );
        if let (Some(mine), Some(theirs)) = (h.profit_object, o.profit_object)
            && mine != theirs
        {
            out.push(FieldError::new(
                f.profit_object.name(),
                format!(
                    "Об'єкт оподаткування {period} року вже вказано {at}: {}. Об'єкт року — один показник його декларації (рядок 04), він зменшує базу податку на виведений капітал один раз за всіма рішеннями (п. 60 підрозд. 4 розд. XX ПКУ)",
                    kernel::format_amount_ua(theirs)
                ),
            ));
        }
        let (mine, theirs) = (paid_outside(h), paid_outside(&o));
        if h.profit_object.is_some() && o.profit_object.is_some() && mine != theirs {
            out.push(FieldError::new(
                f.profit_paid_outside.name(),
                format!(
                    "Виплачене з прибутку {period} року поза програмою вже вказано {at}: {}. Це сума року, а не рішення — вкажіть ту саму",
                    kernel::format_amount_ua(theirs)
                ),
            ));
        }
        if !out.is_empty() {
            break;
        }
    }
    Ok(out)
}

/// Some part of the calendar year `y` on the special conditions (a record of the status dated in
/// the year that turns them on, or the special conditions on 31 December).
fn special_some_of_year(ctx: &dyn engine::BoundedReads, org: &Id, y: i32) -> Result<bool> {
    let year = calendar_year(y)?;
    if special_on(ctx, org, year.last_day())? {
        return Ok(true);
    }
    for (from, _) in ctx.diia_city_history(org)? {
        if year.contains(from) && special_on(ctx, org, from)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// П. 60 підрозд. 4 розд. XX ПКУ (Закон № 1946-IX; текст звірено з zakon.rada.gov.ua 12.11.2026):
/// «У разі здійснення емітентом корпоративних прав, який є резидентом Дія Сіті - платником податку
/// на особливих умовах, операції з виплати дивідендів за результатами податкового (звітного)
/// періоду, протягом якого такий емітент … не був резидентом Дія Сіті - платником податку на
/// особливих умовах, така операція підлягає оподаткуванню … в сумі перевищення дивідендів, що
/// виплачуються, над значенням об'єкта оподаткування податком на прибуток підприємств за такий
/// податковий (звітний) період». The closing module reduces the base using the fields of the
/// decision. For such a year, a decision of a resident on the special conditions warns when the
/// object is not entered. When the regime changed during the year, it also warns: only the
/// dividends from the profit of the part on the general conditions are reduced, and the decision
/// states how much (a provisional decision).
pub fn profit_warnings(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    date: Date,
    h: &DividendsHeaderDraft,
) -> Result<Vec<Notice>> {
    let Some(period) = h.profit_period else {
        return Ok(Vec::new());
    };
    let y = period.number();
    if !special_on(ctx, org, date)? || special_all_year(ctx, org, y)? {
        return Ok(Vec::new());
    }
    let f = DividendsHeader::F;
    let why = not_special_year_text(ctx, org, y, date)?;
    let mut out = Vec::new();
    if h.profit_object.is_none() {
        out.push(Notice::on(
            FinanceNotice::DividendsProfitObjectMissing,
            FieldError::new(
                f.profit_object.name(),
                format!(
                "Прибуток {y} року: {why}. За п. 60 підрозд. 4 розд. XX ПКУ дивіденди з прибутку такого періоду оподатковуються податком на виведений капітал лише в сумі перевищення над об'єктом оподаткування податком на прибуток за той період, один раз за всіма виплатами. Заповніть об'єкт (рядок 04 декларації за {y} рік): без нього база не зменшується"
                ),
            ),
        ));
    }
    if special_some_of_year(ctx, org, y)? {
        out.push(Notice::on(
            FinanceNotice::DividendsTransitionYear,
            FieldError::new(
                f.profit_before_transition.name(),
                format!(
                "{y} рік — рік переходу: режим оподаткування змінювався протягом року ({why}). На об'єкт частини року на загальних умовах зменшуються лише дивіденди з її прибутку — вкажіть їх за протоколом (не більше чистого прибутку цієї частини); без суми база не зменшується. Це тимчасове рішення — правило уточнюється"
                ),
            ),
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::TypedRow as _;

    fn card(kind: Option<CounterpartyKind>) -> CatalogItem {
        let mut data = Row::new();
        if let Some(k) = kind {
            data.write(CounterpartyData::F.kind, k);
        }
        CatalogItem {
            data,
            ..CatalogItem::new(engine::kinds::Counterparty::CODE, "ТОВ «Учасник»")
        }
    }

    /// The kind decides the withholding of a participant (пп. 170.5.2, 170.5.5 ПКУ): a card
    /// without it is an error that names the card, never a legal entity by default.
    #[test]
    fn a_card_without_its_kind_is_an_error_not_a_legal_entity() {
        let Err(Error::Validation { messages }) = kind_of_card(&card(None)) else {
            panic!("a blank kind must be refused");
        };
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].field, CounterpartyData::F.kind.name());
        assert_eq!(
            messages[0].message,
            "У картці контрагента «ТОВ «Учасник»» не вказано вид контрагента"
        );
        let person = kind_of_card(&card(Some(CounterpartyKind::Person))).unwrap();
        assert!(is_individual(person));
        let legal = kind_of_card(&card(Some(CounterpartyKind::Legal))).unwrap();
        assert!(!is_individual(legal));
    }
}
