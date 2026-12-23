//! A payer's tax calendar: the obligations of a year with their deadlines and payments
//! (`fop.tax_calendar`, RPC `fop.calendar.get`).
//!
//! The same functions as the closing steps compute the amounts from the data, so the calendar is
//! right before the months are closed. Payments are the debit turnovers of the tax accounts by the
//! subconto `tax` (payment: Дт 641/642/651 Кт 311), allocated to the obligations of the tax in the
//! order of their deadlines.

use engine::acc;
use std::collections::BTreeMap;

use chrono::Datelike;
use engine::prelude::*;
use kernel::OnDate;
use kernel::{Year, dates};
use schemars::JsonSchema;
use serde::Serialize;

use crate::domain::calendar;
use crate::domain::decl_period::DeclPeriod;
use crate::model::policy::{EsvSchedule, FopPolicy};
use crate::model::rates::YearRates;
use crate::model::status::{Group, Timeline};
use crate::model::taxes::FopTax;
use crate::queries::{declaration, esv, fixed_month, general, payments};

/// One line of the calendar.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FopObligation")]
pub struct Obligation {
    pub due: Date,
    /// `single_tax`, `military_levy`, `esv`, `pdfo`, `declaration`.
    #[schemars(with = "String")]
    pub kind: ObligationKind,
    pub label: String,
    pub period: String,
    /// Code of the tax (catalog `tax`); empty for a declaration.
    #[serde(serialize_with = "tax_code")]
    #[schemars(with = "String")]
    pub tax: Option<FopTax>,
    pub accrued: Amount,
    pub paid: Amount,
    pub balance: Amount,
    /// `PAID`, `OVERDUE` or `DUE`; with nothing accrued and nothing paid, `PENDING` before the
    /// deadline and `NONE` after it; for a declaration, `FILED` (its filing is in the journal of
    /// submissions), otherwise `DUE` or `PAST`.
    pub status: ObligationStatus,
    /// For a declaration, the report whose filing in the journal of submissions decides `FILED`.
    #[serde(skip)]
    #[schemars(skip)]
    pub report: Option<(&'static str, regforms::ReportPeriod)>,
}

/// What an obligation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ObligationKind {
    SingleTax,
    MilitaryLevy,
    Esv,
    Pdfo,
    Declaration,
}

impl ObligationKind {
    /// The order of the obligations due on one day: the tax first (the largest payment), then the
    /// levy, ЄСВ, ПДФО and the declaration (the panel shows the first few).
    fn rank(self) -> u8 {
        match self {
            ObligationKind::SingleTax => 0,
            ObligationKind::MilitaryLevy => 1,
            ObligationKind::Esv => 2,
            ObligationKind::Pdfo => 3,
            ObligationKind::Declaration => 4,
        }
    }
}

/// The state of an obligation today; the label is what the column «Стан» of the report shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum ObligationStatus {
    #[value(code = "PAID", label = "сплачено")]
    Paid,
    #[value(code = "OVERDUE", label = "прострочено")]
    Overdue,
    #[value(code = "DUE", label = "очікується")]
    Due,
    /// Nothing accrued and nothing paid before the deadline.
    #[value(code = "PENDING", label = "очікується")]
    Pending,
    /// Nothing accrued and nothing paid after the deadline.
    #[value(code = "NONE", label = "не нараховано")]
    None,
    /// A declaration after its deadline.
    #[value(code = "PAST", label = "строк минув")]
    Past,
    /// A filed declaration, as shown by the receipt, the marker of the document or of the report,
    /// or the opening data (`regforms::filing`).
    #[value(code = "FILED", label = "подано")]
    Filed,
}

engine::labelled_codes!(ObligationStatus, "FopObligationStatus");

/// The tax code of an obligation as the JSON carries it (empty for a declaration).
fn tax_code<S: serde::Serializer>(
    tax: &Option<FopTax>,
    s: S,
) -> std::result::Result<S::Ok, S::Error> {
    // saturate: a blank tax serializes blank
    s.serialize_str(tax.map_or("", FopTax::code))
}

/// An obligation before the payments are allocated ([`calendar`] sets the status).
fn ob(
    due: Date,
    kind: ObligationKind,
    label: String,
    period: String,
    tax: Option<FopTax>,
    accrued: Amount,
) -> Obligation {
    Obligation {
        due,
        kind,
        label,
        period,
        tax,
        accrued,
        paid: Amount::ZERO,
        balance: accrued,
        status: ObligationStatus::Pending,
        report: None,
    }
}

/// The report under which the declaration of `dp` of `year` is in the journal of submissions: the
/// form that the declaration document names (`DeclForm`).
fn declaration_report(
    form: crate::documents::fop_declaration::DeclForm,
    dp: DeclPeriod,
    year: Year,
) -> Option<(&'static str, regforms::ReportPeriod)> {
    dp.tax_period(year)
        .map(|p| (form.code(), regforms::ReportPeriod::from(p)))
}

fn g3_tax(d: &declaration::Declaration, rates: &YearRates) -> Amount {
    d.g3_tax(rates)
}

/// The hint for an advance of groups 1–2 that falls due on a day off: the term is not moved forward
/// (ЗІР 126.05 № 43309), so the payment is due by the last working day before it, which is the day
/// the ДПС tax calendar shows. Empty on a working day.
fn advance_day_off_hint(cal: &engine::calendar::NormCalendar, due: Date) -> String {
    if cal.is_working_day(due) {
        return String::new();
    }
    format!(
        " ({} — вихідний: ДПС строк не переносить, сплатіть не пізніше {})",
        kernel::format_date_ua(due),
        kernel::format_date_ua(cal.previous_working_day(due))
    )
}

/// Obligations of a year (before payments).
fn raw(ctx: &ReadCtx<'_>, org: &Id, year: Year) -> Result<Vec<Obligation>> {
    let t = Timeline::load(ctx, org)?;
    let mut out = Vec::new();
    let (from, to) = (year.first_day(), year.last_day());
    if t.periods(from, to).is_empty() {
        return Ok(out);
    }
    let legal = crate::model::status::org_kind(ctx, org)? == engine::core_catalogs::OrgKind::Legal;
    let rates = YearRates::load(ctx, year)?;
    let policy = FopPolicy::of(ctx, org, year.last_day())?;
    let count = crate::model::policy::payment_count(ctx, org, year.last_day())?;
    let cal = engine::calendar::NormCalendar::load(ctx)?;
    for p in year.first_period().through(year.last_period()) {
        let m = p.month();
        if !legal
            && let Some(f) = fixed_month::fixed_month(ctx, org, &t, p)?
                // A month before the start of the books: its obligations are the facts of the
                // opening data.
                .or_before_start(|_| None)
        {
            let due = calendar::monthly_advance(&cal, p)?;
            let hint = advance_day_off_hint(&cal, due);
            let tax_due = f.single_tax + f.excess_tax;
            if !tax_due.is_zero() {
                out.push(ob(
                    due,
                    ObligationKind::SingleTax,
                    format!("Єдиний податок групи {}{hint}", f.group),
                    p.label_ua(),
                    Some(FopTax::SingleTaxFop),
                    tax_due,
                ));
            }
            if !f.military_levy.is_zero() {
                out.push(ob(
                    due,
                    ObligationKind::MilitaryLevy,
                    format!("Військовий збір ФОП{hint}"),
                    p.label_ua(),
                    Some(FopTax::MilitaryLevyFop),
                    f.military_levy,
                ));
            }
        }
        if let Some(dp) = DeclPeriod::of_month(m) {
            let q_from = p.quarter_start().first_day();
            let in_g3 = t
                .periods(q_from, p.last_day())
                .iter()
                .any(|(_, _, s)| s.group == Some(Group::G3));
            if in_g3 {
                // The tax of the reporting declarations (a later refund of an advance changes the
                // period of the receipt through a clarifying declaration).
                let now = declaration::declaration_as_of(ctx, org, year, dp, dp.end(year))?;
                let prev = match dp.prev() {
                    Some(pp) => Some(declaration::declaration_as_of(
                        ctx,
                        org,
                        year,
                        pp,
                        pp.end(year),
                    )?),
                    None => None,
                };
                let dl = calendar::quarterly(&cal, p.last_day(), count)?;
                let st = g3_tax(&now, &rates)
                    // saturate: no previous declaration: nothing declared before
                    - prev.as_ref().map(|d| g3_tax(d, &rates)).unwrap_or_default();
                let code = if legal {
                    FopTax::SingleTaxLegal
                } else {
                    FopTax::SingleTaxFop
                };
                // The tax of the quarter (row 14 = 12 − 13), not of the cumulative period.
                out.push(ob(
                    dl.pay,
                    ObligationKind::SingleTax,
                    "Єдиний податок групи 3".into(),
                    dp.quarter_label(year),
                    Some(code),
                    st,
                ));
                // The military levy of group 3, legal entities included; it is due 10 days after
                // the declaration deadline (пп. 1.11 п. 16¹ підрозд. 10 розд. XX ПКУ).
                let ml = now.levy_accrued()
                    - prev
                        .as_ref()
                        .map(declaration::Declaration::levy_accrued)
                        // saturate: no previous declaration: nothing declared before
                        .unwrap_or_default();
                let (label, code) = if legal {
                    (
                        "Військовий збір юридичної особи групи 3",
                        FopTax::MilitaryLevyLegal,
                    )
                } else {
                    ("Військовий збір ФОП групи 3", FopTax::MilitaryLevyFop)
                };
                out.push(ob(
                    dl.pay,
                    ObligationKind::MilitaryLevy,
                    label.into(),
                    dp.quarter_label(year),
                    Some(code),
                    ml,
                ));
                let form = if legal {
                    crate::documents::fop_declaration::DeclForm::J0103509
                } else {
                    crate::documents::fop_declaration::DeclForm::F0103309
                };
                out.push(Obligation {
                    report: declaration_report(form, dp, year),
                    ..ob(
                        dl.submit,
                        ObligationKind::Declaration,
                        format!("Декларація платника ЄП за {}", dp.label_of(year)),
                        dp.label_of(year),
                        None,
                        Amount::ZERO,
                    )
                });
            }
            if !legal && general::general_in(&t, p) {
                let now = general::general_tax(ctx, org, year, p.last_day())?;
                let prev = if m > 3 {
                    Some(general::general_tax(
                        ctx,
                        org,
                        year,
                        p.prev_quarter().last_day(),
                    )?)
                } else {
                    None
                };
                let due = if m == 12 {
                    Some(calendar::general_annual(&cal, year, count)?.pay)
                } else {
                    // Before 01.01.2016 there was no quarterly advance from the income book (Закон
                    // № 909-VIII), so the quarter has no advance (`GENERAL_ADVANCE_BEFORE_2016`).
                    crate::model::rates::FOP_GENERAL_ADVANCE_DAY
                        .on(ctx, p.next().first_day())?
                        .map(|day| calendar::general_advance(&cal, day, p))
                        .transpose()?
                };
                if let Some(due) = due {
                    let label = if m == 12 {
                        format!("{year} рік")
                    } else {
                        format!("{} квартал {year}", p.quarter())
                    };
                    out.push(ob(
                        due,
                        ObligationKind::Pdfo,
                        "ПДФО ФОП (загальна система)".into(),
                        label.clone(),
                        Some(FopTax::PdfoFop),
                        // saturate: no previous declaration: nothing declared before
                        now.pdfo - prev.as_ref().map(|g| g.pdfo).unwrap_or_default(),
                    ));
                    out.push(ob(
                        due,
                        ObligationKind::MilitaryLevy,
                        "Військовий збір ФОП на загальній системі".into(),
                        label,
                        Some(FopTax::MilitaryLevyFopGeneral),
                        now.military_levy
                            // saturate: no previous declaration: nothing declared before
                            - prev.as_ref().map(|g| g.military_levy).unwrap_or_default(),
                    ));
                }
            }
        }
        if !legal {
            let quarterly = policy.esv_schedule != EsvSchedule::Monthly;
            if quarterly && p.is_quarter_end() {
                let mut sum = Amount::ZERO;
                let mut q = p.quarter_start();
                loop {
                    if let Some(e) = esv::esv_month(ctx, org, &t, q)? {
                        sum += e.esv;
                    }
                    if q == p {
                        break;
                    }
                    q = q.next();
                }
                if !sum.is_zero() {
                    out.push(ob(
                        calendar::esv_quarter(&cal, p)?,
                        ObligationKind::Esv,
                        "ЄСВ за себе".into(),
                        format!("{} квартал {year}", p.quarter()),
                        Some(FopTax::EsvSelf),
                        sum,
                    ));
                }
            } else if !quarterly
                && let Some(e) = esv::esv_month(ctx, org, &t, p)?
                && !e.esv.is_zero()
            {
                // The monthly schedule of the policy: «до 20 числа» of the next month, the day of
                // ч. 8 ст. 9 Закону № 2464-VI (`calendar::esv_quarter`), i.e. not later than the
                // 19th.
                let due = calendar::esv_due(&cal, p.next())?;
                out.push(ob(
                    due,
                    ObligationKind::Esv,
                    "ЄСВ за себе".into(),
                    p.label_ua(),
                    Some(FopTax::EsvSelf),
                    e.esv,
                ));
            }
        }
    }
    out.extend(opening_debts(ctx, org, &t, year)?);
    merge_same(&mut out);
    if !legal
        && !t.quarterly_year(year)
        && t.periods(year.first_day(), year.last_day())
            .iter()
            .any(|(_, _, s)| s.is_single())
    {
        let dl = calendar::annual(&cal, year, count)?;
        out.push(Obligation {
            report: declaration_report(
                crate::documents::fop_declaration::DeclForm::F0103407,
                DeclPeriod::Year,
                year,
            ),
            ..ob(
                dl.submit,
                ObligationKind::Declaration,
                format!("Декларація платника ЄП за {year} рік (F0103407)"),
                format!("{year} рік"),
                None,
                Amount::ZERO,
            )
        });
    }
    Ok(out)
}

/// The debts of the payer's taxes in the opening balances (Дт 00 Кт 641 / 642 / 651 by the subconto
/// `tax`, document «Введення залишків»): obligations of the periods before the start of accounting
/// that are still unpaid. They are due by the deadline of the last period that ended on or before
/// the date of the balances: the declaration of the 3rd group (п. 295.3 ПКУ, пп. 1.11 п. 16¹
/// підрозд. 10 розд. XX ПКУ), or the quarter of ЄСВ за себе (ч. 8 ст. 9 Закону № 2464-VI); other
/// taxes are due on the first day of accounting. A payment of the year covers them first, in the
/// order of the deadlines, like any other obligation.
fn opening_debts(ctx: &ReadCtx<'_>, org: &Id, t: &Timeline, year: Year) -> Result<Vec<Obligation>> {
    let legal = crate::model::status::org_kind(ctx, org)? == engine::core_catalogs::OrgKind::Legal;
    let count = crate::model::policy::payment_count(ctx, org, year.last_day())?;
    let cal = engine::calendar::NormCalendar::load(ctx)?;
    let mut out = Vec::new();
    for own in FopTax::ALL {
        // A tax not seeded or without an account has no balances.
        let Some(tax) = own.find(ctx)? else {
            continue;
        };
        let account = engine::core_catalogs::tax_account(&tax)?;
        let id = tax.id.to_string();
        let mut by_date: BTreeMap<Date, Amount> = BTreeMap::new();
        for e in ctx.gl_entries(&EntryQuery {
            org: Some(*org),
            to: Some(year.last_day()),
            dr: Some(acc::OPENING_BALANCES.code().into()),
            cr: Some(account.clone()),
            ..Default::default()
        })? {
            if e.entry.cr_sub[0].as_deref() == Some(id.as_str()) {
                *by_date.entry(e.moment.date).or_default() += e.entry.amount;
            }
        }
        for (date, amount) in by_date {
            if !amount.is_positive() {
                continue;
            }
            // The last quarter that ended on the date of the balances (or before it).
            let p = Period::of(date);
            let q_end = if p.is_quarter_end() && date == p.last_day() {
                p
            } else {
                p.quarter_start().prev()
            };
            let start = dates::next_day(date);
            let g3 = legal
                || t.on(start)
                    .map(OnDate::into_value)
                    .is_some_and(|s| s.group == Some(Group::G3));
            let quarter_label = || {
                DeclPeriod::of_month(q_end.month())
                    .map(|dp| dp.label_of(q_end.year_of()))
                    .unwrap_or_else(|| format!("{} квартал {}", q_end.quarter(), q_end.year()))
            };
            let pay_by_declaration =
                || -> Result<Date> { Ok(calendar::quarterly(&cal, q_end.last_day(), count)?.pay) };
            let on_start = || format!("до {}", start.format("%d.%m.%Y"));
            let (kind, due, period) = match (own, g3) {
                (FopTax::SingleTaxFop | FopTax::SingleTaxLegal, true) => (
                    ObligationKind::SingleTax,
                    pay_by_declaration()?,
                    quarter_label(),
                ),
                (FopTax::MilitaryLevyFop | FopTax::MilitaryLevyLegal, true) => (
                    ObligationKind::MilitaryLevy,
                    pay_by_declaration()?,
                    quarter_label(),
                ),
                (FopTax::EsvSelf, _) => {
                    // The contributions for the months of the start quarter before the start (from
                    // the opening data) belong to that quarter and are due after it (ч. 8 ст. 9
                    // Закону № 2464-VI), so they are not an overdue debt of the quarter before.
                    // Only the rest of the balance belongs to the quarter before.
                    let current = opening_esv_of_quarter(ctx, org, date)?.min_of(amount);
                    if current.is_positive() {
                        let q = p.quarter_start().next().next();
                        let due = calendar::esv_quarter(&cal, q)?;
                        // It goes by the year of its quarter, as the ЄСВ of the quarter does
                        // (`raw`), whatever the year of the deadline: the calendar of the next year
                        // carries it.
                        if q.year() == year.get() {
                            out.push(ob(
                                due,
                                ObligationKind::Esv,
                                // The same row as the ЄСВ of the quarter (`raw`), so the quarter
                                // has one obligation (3 804,68 + 1 902,34 = 5 707,02).
                                "ЄСВ за себе".into(),
                                format!("{} квартал {}", q.quarter(), q.year()),
                                Some(own),
                                current,
                            ));
                        }
                    }
                    let rest = amount - current;
                    if !rest.is_positive() {
                        continue;
                    }
                    let due = calendar::esv_quarter(&cal, q_end)?;
                    if year.contains(due) {
                        out.push(ob(
                            due,
                            ObligationKind::Esv,
                            format!("{} — борг на початок обліку", tax.name),
                            format!("{} квартал {}", q_end.quarter(), q_end.year()),
                            Some(own),
                            rest,
                        ));
                    }
                    continue;
                }
                (FopTax::SingleTaxFop | FopTax::SingleTaxLegal, false) => {
                    (ObligationKind::SingleTax, start, on_start())
                }
                (FopTax::MilitaryLevyFop | FopTax::MilitaryLevyLegal, false)
                | (FopTax::MilitaryLevyFopGeneral, _) => {
                    (ObligationKind::MilitaryLevy, start, on_start())
                }
                (FopTax::PdfoFop, _) => (ObligationKind::Pdfo, start, on_start()),
            };
            if !year.contains(due) {
                continue;
            }
            out.push(ob(
                due,
                kind,
                format!("{} — борг на початок обліку", tax.name),
                period,
                Some(own),
                amount,
            ));
        }
    }
    Ok(out)
}

/// One obligation per tax, period and deadline: the ЄСВ contributions for the months of the start
/// quarter before the start (the opening debt) are merged into the ЄСВ of the quarter.
fn merge_same(list: &mut Vec<Obligation>) {
    let mut out: Vec<Obligation> = Vec::with_capacity(list.len());
    for o in list.drain(..) {
        match out.iter_mut().find(|x| {
            x.kind == o.kind
                && x.tax == o.tax
                && x.due == o.due
                && x.period == o.period
                && x.label == o.label
        }) {
            Some(x) => {
                x.accrued += o.accrued;
                x.balance += o.balance;
            }
            None => out.push(o),
        }
    }
    *list = out;
}

/// The ЄСВ за себе that the opening data hold for the months of the quarter of `date` up to `date`
/// (the day of the opening balances, the day before the start of the books): the part of the
/// opening debt of ЄСВ that belongs to the current quarter.
fn opening_esv_of_quarter(ctx: &ReadCtx<'_>, org: &Id, date: Date) -> Result<Amount> {
    let start = dates::next_day(date);
    let Some(o) = crate::queries::opening::of_year(ctx, org, Year::of(start))? else {
        return Ok(Amount::ZERO);
    };
    let q_start = Period::of(date).quarter_start();
    let mut sum = Amount::ZERO;
    let mut p = q_start;
    while p.last_day() <= date {
        if let Some(e) = o.esv_of(p) {
            sum += crate::queries::esv::opening_month(ctx, e)?.esv;
        }
        p = p.next();
    }
    Ok(sum)
}

/// The calendar of a year with payments allocated and statuses.
pub fn calendar(ctx: &ReadCtx<'_>, org: &Id, year: Year) -> Result<Vec<Obligation>> {
    let mut list = raw(ctx, org, year)?;
    // Obligations of the previous year still due this year take the first payments (there is no
    // year before the year 1 of the calendar, so nothing carries over).
    let before = match year.prev() {
        Some(prev) => raw(ctx, org, prev)?,
        None => Vec::new(),
    };
    let carry: Vec<Obligation> = before
        .into_iter()
        .filter(|o| o.due.year() >= year.get() && !o.accrued.is_zero())
        .collect();
    let mut by_tax: BTreeMap<FopTax, Amount> = BTreeMap::new();
    for t in FopTax::ALL {
        let paid = payments::tax_paid(
            ctx,
            org,
            t,
            year.first_day(),
            // 31 December of the next year
            dates::add_years(year.last_day(), 1),
        )?;
        by_tax.insert(t, paid);
    }
    for c in &carry {
        if let Some(left) = c.tax.and_then(|t| by_tax.get_mut(&t)) {
            let take = (*left).min_of(c.accrued.max_of(Amount::ZERO));
            *left -= take;
        }
    }
    list.sort_by(|a, b| a.due.cmp(&b.due).then(a.kind.rank().cmp(&b.kind.rank())));
    let today = ctx.today();
    // The filing of the declarations comes from the journal of submissions, the same state as the
    // grid of «Регламентована звітність» and the document.
    let book = regforms::filing::book(ctx, org)?;
    for o in &mut list {
        if o.kind == ObligationKind::Declaration {
            let filed = o
                .report
                .is_some_and(|(form, period)| book.state(form, &period, None).is_filed());
            o.status = if filed {
                ObligationStatus::Filed
            } else if o.due < today {
                ObligationStatus::Past
            } else {
                ObligationStatus::Due
            };
            continue;
        }
        if let Some(left) = o.tax.and_then(|t| by_tax.get_mut(&t)) {
            let take = (*left).min_of(o.accrued.max_of(Amount::ZERO));
            *left -= take;
            o.paid = take;
        }
        o.balance = o.accrued - o.paid;
        // Nothing accrued and nothing paid is not «сплачено»: before its deadline the obligation is
        // expected, after it there was nothing to pay. (Otherwise the single tax of a quarter not
        // closed yet would show «0,00 / 0,00 / сплачено».)
        let nothing = o.accrued.is_zero() && o.paid.is_zero();
        o.status = if nothing && o.due >= today {
            ObligationStatus::Pending
        } else if nothing {
            ObligationStatus::None
        } else if !o.balance.is_positive() {
            ObligationStatus::Paid
        } else if o.due < today {
            ObligationStatus::Overdue
        } else {
            ObligationStatus::Due
        };
    }
    Ok(list)
}
