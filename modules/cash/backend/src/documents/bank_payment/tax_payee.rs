//! Payee details and the default purpose of tax payments (`cash.bank_payment`, «Сплата податків і
//! зборів»).
//!
//! Source: Інструкція про безготівкові розрахунки … (постанова Правління НБУ від 29.07.2022 № 163):
//! a payment instruction must carry the payee's name, code and account and the purpose of the
//! payment. Taxes are paid to the State Treasury accounts opened for a budget classification code
//! (ККДБ) and a territorial community, and the payee is the Treasury body («ГУК у
//! м.Києві/м.Київ/11010100»); ЄСВ is paid to the account of the tax authority (ГУ ДПС).
//!
//! The purpose of a payment to the budget follows the Порядок заповнення реквізиту «Призначення
//! платежу» (наказ Мінфіну від 22.03.2023 № 148, z0528-23; the former format «*;101;<код
//! платника>;…;<ККДБ>;» of наказ № 666 lost force on 01.07.2023, п. 3 of the order). Under розд. II
//! п. 1, 2 a payer of taxes, fees and ЄСВ fills in only two fields: «Код виду сплати» (додаток 1;
//! 101 for «Сплата суми податків, зборів, платежів, єдиного внеску») and «Додаткова інформація
//! запису», which holds «інформацію щодо переказу коштів у довільній формі» (приклад 4: 101 /
//! «єдиний внесок, нарахований на суму заробітної плати за першу половину лютого 2022 року»). The
//! payer code and the budget classification code are not part of the purpose: the first is a
//! separate detail, the second is in the payee account. A purpose kept as one line of text joins
//! the two fields with «;» without spaces. The order does not fix a separator for these two fields;
//! it uses «;» between the components of the purpose in розд. II п. 7 and розд. III п. 1
//! (unverified: формат обміну з банком, де поля окремі).
//!
//! The payee of a tax payment is the document's counterparty if one is chosen (the tax authority
//! with its account). Otherwise it is the details stored in the `tax` catalog item: `payeeName`,
//! `payeeCode`, `payeeIban`. This is a card setting that the accountant enters from the tax body's
//! list of accounts (a Treasury account is not a norm, and the program seeds no invented one). The
//! seeder `cash.tax_payees` ([`crate::setup::seed`]) fills only the taxes paid to a м. Київ account
//! opened for the city as a whole: the military levy, the VAT and an employer's ЄСВ (the account of
//! ГУ ДПС у м. Києві). An organization elsewhere enters its own accounts (or chooses the
//! counterparty in the document). A м. Київ Treasury account that changes by dates (the military
//! levy) is taken as of the payment date ([`tax_payee_on`]). The PDFO, the profit tax and the
//! single tax have no default, because in Kyiv they are credited to the budget of the payer's
//! district.

use engine::typed::{Kind, TypedRow};

use super::model::BankPaymentOp;
use crate::documents::money_common::model::BankRequisites;
use crate::model::ops::Op;
use crate::rules::notices::CashNotice;
use chrono::{Datelike, NaiveDate};
use engine::calendar::{FilingPeriod, NormCalendar};
use engine::notice::Notice;
use engine::prelude::*;
use kernel::Period;

/// МФО of the State Treasury of Ukraine (the payee's payment service provider of budget
/// accounts).
pub const TREASURY_MFO: &str = "899998";

/// Name of the payee's payment service provider for Treasury accounts.
pub const TREASURY_BANK: &str = "Казначейство України (ел. адм. подат.)";

/// Payment type code «Сплата суми податків, зборів, платежів, єдиного внеску» (наказ Мінфіну № 148,
/// додаток 1; розд. II п. 4: a payment without a known code counts as 101).
pub const PAYMENT_KIND: &str = "101";

/// Payment type code «Сплата коштів у рахунок погашення податкового боргу / заборгованості з
/// єдиного внеску / грошових зобов'язань» (наказ Мінфіну № 148, додаток 1; розд. II п. 2, приклади
/// 5, 6: «податковий борг з податку на прибуток», «заборгованість з єдиного внеску»). A single tax
/// payer's own tax paid after its deadline is a tax debt (ПКУ пп. 14.1.175: an agreed obligation
/// not paid in time), and ЄСВ paid late is an arrear (Закон № 2464-VI ст. 1 п. 6 «недоїмка»).
pub const DEBT_PAYMENT_KIND: &str = "140";

/// Payee details of a tax (the type used by the `engine::ports::BudgetPayee` extension point).
pub use engine::ports::TaxPayee;

/// The payee details of a tax item, if all three are filled in; a malformed stored value is
/// reported as an error on its field.
pub fn tax_payee(tax: &CatalogItem) -> Result<Option<TaxPayee>> {
    let card = tax
        .data_draft::<engine::core_catalogs::TaxData>()
        .strict()?;
    // saturate: an unfilled detail is blank, and then there is no payee (all three are required
    // below)
    let text = |v: Option<String>| v.as_deref().map(str::trim).unwrap_or_default().to_string();
    let p = TaxPayee {
        name: text(card.payee_name),
        code: text(card.payee_code),
        iban: text(card.payee_iban),
    };
    Ok((!p.name.is_empty() && !p.code.is_empty() && !p.iban.is_empty()).then_some(p))
}

/// The payee details of a tax item for a payment on `date`. They are those of the card, except that
/// a м. Київ Treasury account that changes by dates (the military levy,
/// `engine::accounting::cash::treasury`) is replaced by the account with the same code in use on
/// that date. The card keeps one of them: a payment of 20.11.2026 goes to the account of
/// 01.07–31.12.2026, one of 20.01.2027 to the regular account.
pub fn tax_payee_on(
    ctx: &dyn engine::BoundedReads,
    tax: &CatalogItem,
    date: NaiveDate,
) -> Result<Option<TaxPayee>> {
    let Some(p) = tax_payee(tax)? else {
        return Ok(None);
    };
    let accounts = engine::accounting::cash::treasury::accounts(ctx)?;
    Ok(Some(
        match engine::accounting::cash::treasury::on_date(&accounts, &p.iban, date) {
            Some(a) => TaxPayee { iban: a.iban, ..p },
            None => p,
        },
    ))
}

/// The payee's payment service provider for an IBAN: the Treasury for its МФО, otherwise a bank
/// from the set of banks; an empty string if it is unknown.
pub fn bank_of_iban(banks: &engine::core_catalogs::bank::BankNames, iban: &str) -> String {
    // The set of banks keyed by МФО includes the Treasury (899998).
    banks.of_iban(iban)
}

/// Taxes withheld from or charged on wages: the PDFO, the military levy and the ESV (one
/// rule for the three).
pub const WAGE_TAXES: &[&str] = &["pdfo", "military_levy", "esv"];

/// Taxes withheld from dividends paid to an individual: the PDFO and the military levy (ПКУ пп.
/// 170.5.4, п. 16¹ підрозд. 10 розд. XX пп. 1.3). The ESV is not charged on dividends (Закон
/// № 2464-VI, ст. 7 ч. 1: its base is wages and fees).
pub const DIVIDEND_TAXES: &[&str] = &["pdfo", "military_levy"];

/// The income paid on the date of a tax payment that the tax is paid with (ПКУ пп. 168.1.2: the
/// tax is paid when the income is paid).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IncomePaid {
    /// The months of the wages paid on the date (`engine::ports::WagePayments`).
    pub wage_months: Vec<Period>,
    /// Dividends paid on the date to a participant the tax was withheld from
    /// ([`crate::documents::money_common::dividends::paid_with_tax_withheld`]).
    pub dividends: bool,
    /// The VAT return period the payment is for, in words: the last one that ended before the date,
    /// as read by the core (`engine::tax_profile::vat_return_period_paid_on`). For example,
    /// «березень 2027 р.» for a monthly payer or «I квартал 2027 р.» for a ФОП with a quarterly
    /// period (п. 202.3 ПКУ).
    pub vat_return: Option<String>,
}

/// The tax period a payment on `date` is for, in words: the previous year for the profit tax (the
/// annual return). For wage taxes ([`WAGE_TAXES`]), the months of the income they are paid with
/// (`paid`): the months of the wages paid on the date (October wages paid on 20.11 give «жовтень»,
/// the first half of November paid on 20.11 gives «листопад») and, for the PDFO and the military
/// levy ([`DIVIDEND_TAXES`]), the month of the dividends paid on the date with the tax withheld
/// from them, labeled as such: «грудень 2026 р. з дивідендів, виплачених 01.12.2026» (a payment on
/// the day of the dividends is a tax of that month, not of the previous one). Without such income
/// on the date it is the previous month. For the other taxes it is the previous month (for VAT, the
/// period of the return).
///
/// Наказ Мінфіну від 22.03.2023 № 148, розд. II п. 2: «Додаткова інформація запису» is free text;
/// its приклад 4 names the period of the income: «єдиний внесок, нарахований на суму заробітної
/// плати за першу половину лютого 2022 року». ПКУ пп. 168.1.2 (the PDFO is paid with the income),
/// пп. 170.5.4 (the PDFO on dividends is withheld when they are accrued), пп. 168.1.5, 49.18.1,
/// п. 57.1 (the PDFO on income accrued but not paid is due within the month after the month of
/// accrual); п. 16¹ підрозд. 10 розд. XX ПКУ, пп. 1.4 (the military levy follows the same order);
/// Закон № 2464-VI, ст. 9 ч. 8 (the ESV for a month is due by the 20th of the next month, and with
/// every payment of wages). So a wage tax paid on a date with no income payment is a tax of the
/// previous month. This fallback is the program's rule, not a norm (unverified).
pub fn tax_period(tax_code: &str, date: NaiveDate, paid: &IncomePaid) -> String {
    let previous_month = || {
        let (y, m) = if date.month() == 1 {
            (date.year() - 1, 12)
        } else {
            (date.year(), date.month() - 1)
        };
        format!("{} {y} р.", print::format::month_name(m))
    };
    let dividends = paid.dividends && DIVIDEND_TAXES.contains(&tax_code);
    match tax_code {
        "profit_tax" => format!("{} рік", date.year() - 1),
        code if WAGE_TAXES.contains(&code) && (dividends || !paid.wage_months.is_empty()) => {
            let mut months = paid.wage_months.clone();
            if dividends && !months.contains(&Period::of(date)) {
                months.push(Period::of(date));
                months.sort();
            }
            let text = months_text(&months);
            match (dividends, paid.wage_months.is_empty()) {
                (false, _) => text,
                (true, true) => format!(
                    "{text} з дивідендів, виплачених {}",
                    kernel::format_date_ua(date)
                ),
                (true, false) => format!(
                    "{text}, зокрема з дивідендів, виплачених {}",
                    kernel::format_date_ua(date)
                ),
            }
        }
        // Takes the payer's VAT return period (read by the core), or the previous month if it was
        // not read.
        "vat" => paid.vat_return.clone().unwrap_or_else(previous_month),
        _ => previous_month(),
    }
}

/// «жовтень 2026 р.», «вересень, жовтень 2026 р.», «грудень 2025 р., січень 2026 р.».
fn months_text(months: &[Period]) -> String {
    let same_year = months.windows(2).all(|w| w[0].year() == w[1].year());
    if same_year {
        format!(
            "{} {} р.",
            months
                .iter()
                .map(|p| print::format::month_name(p.month()))
                .collect::<Vec<_>>()
                .join(", "),
            months[0].year()
        )
    } else {
        months
            .iter()
            .map(|p| format!("{} {} р.", print::format::month_name(p.month()), p.year()))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// The period of a single tax payer's own tax. The 3rd group (and a legal entity on the single tax)
/// declares and pays ЄП and ВЗ by quarters (п. 294.1, 295.3 ПКУ, пп. 1.11 п. 16¹ підрозд. 10
/// розд. XX ПКУ), so the period is the last quarter that ended before the payment. Groups 1–2 pay
/// them in advance for the current month (п. 295.1 ПКУ). ЄСВ за себе is paid by quarters (ч. 8
/// ст. 9 Закону № 2464-VI). `None` if the tax is not one of these or the payer is not on the single
/// tax.
pub fn single_tax_period(tax_code: &str, date: NaiveDate, group: Option<u8>) -> Option<String> {
    // Gives the quarter before the date's quarter: «IV квартал 2025 р.» in January–March 2026.
    let last_quarter = || {
        format!(
            "{} р.",
            kernel::TaxPeriod::quarter_of(Period::of(date))
                .prev()
                .label_ua()
        )
    };
    let group = group?;
    match tax_code {
        "single_tax_fop" | "single_tax_legal" | "military_levy_fop" | "military_levy_legal"
            if group == 3 =>
        {
            Some(last_quarter())
        }
        "single_tax_fop" | "military_levy_fop" if group <= 2 => Some(format!(
            "{} {} р.",
            print::format::month_name(date.month()),
            date.year()
        )),
        "esv_self" => Some(last_quarter()),
        _ => None,
    }
}

/// The last day of the quarter that ended before `date` (31.03, 30.06, 30.09, 31.12 of the
/// previous year in January–March).
fn last_quarter_end(date: NaiveDate) -> NaiveDate {
    kernel::dates::prev_day(kernel::dates::first_day_of_quarter(date))
}

/// The deadline for the period that [`single_tax_period`] names for a payment on `date`. These are
/// the same deadlines as in the `mod-fop` tax calendar (`domain::calendar`), by the core norms as
/// read by the production calendar `cal` ([`engine::calendar::NormCalendar`]); `None` if it is not
/// a single tax payer's own tax:
/// * ЄП and ВЗ of the 3rd group (a legal entity too): the days of п. 57.1 after the 40th day
///   following the quarter (п. 295.3, пп. 49.18.2 ПКУ; пп. 1.11 п. 16¹ підрозд. 10 розд. XX ПКУ),
///   by the core's shared rule [`engine::calendar::NormCalendar::declaration_deadlines`]: counted
///   from the unmoved 40th day by default, or from the day moved by п. 49.20 with the policy option
///   `tax.paymentDueFromMovedDeadline` (`count`); the last day is moved off a day off while абз. 13
///   п. 57.1 is in force;
/// * ЄП and ВЗ of groups 1–2: paid in advance no later than the day set by the norm
///   `single_tax_advance_day` of the current month (п. 295.1 ПКУ; абз. 1 пп. 1.11 п. 16¹);
/// * ЄСВ за себе: «до 20 числа» of the month after the quarter, that is the 19th; a day off moves
///   it to the next working day (ч. 8 ст. 9 Закону № 2464-VI; unverified).
pub fn single_tax_deadline(
    cal: &NormCalendar,
    tax_code: &str,
    date: NaiveDate,
    group: Option<u8>,
    count: engine::calendar::PaymentCount,
) -> Result<Option<NaiveDate>> {
    let Some(group) = group else {
        return Ok(None);
    };
    let quarter_end = last_quarter_end(date);
    Ok(match tax_code {
        "single_tax_fop" | "single_tax_legal" | "military_levy_fop" | "military_levy_legal"
            if group == 3 =>
        {
            Some(
                cal.declaration_deadlines(FilingPeriod::Quarter, quarter_end, count)?
                    .pay,
            )
        }
        "single_tax_fop" | "military_levy_fop" if group <= 2 => {
            Some(cal.single_tax_advance(Period::of(date))?)
        }
        // No quarterly term before 13.10.2012 (`esv_self_quarter_day` not in force): no deadline.
        "esv_self" => cal.esv_self_due(Period::of(quarter_end).next())?,
        _ => None,
    })
}

/// The payment type code of a tax paid on `date`: [`DEBT_PAYMENT_KIND`] (140) for a single tax
/// payer's own tax paid after the deadline of its period ([`single_tax_deadline`]), otherwise
/// [`PAYMENT_KIND`] (101). Other taxes keep 101, because the payment alone does not tell their
/// period (ПДФО and ВЗ are paid with the income).
pub fn payment_kind(
    cal: &NormCalendar,
    tax_code: &str,
    date: NaiveDate,
    single_group: Option<u8>,
    count: engine::calendar::PaymentCount,
) -> Result<&'static str> {
    Ok(
        match single_tax_deadline(cal, tax_code, date, single_group, count)? {
            Some(due) if date > due => DEBT_PAYMENT_KIND,
            _ => PAYMENT_KIND,
        },
    )
}

/// The default purpose of a tax payment (наказ Мінфіну № 148, розд. II п. 2): the payment type code
/// and the free-form additional information, `101;<податок> за <період>`, or `140;…` for a single
/// tax payer's own tax paid after its deadline ([`payment_kind`]). `single_group` is the payer's
/// single tax group on the date (for the period of the payer's own taxes, [`single_tax_period`]).
/// `paid` is the income paid on the date together with which the tax is paid ([`tax_period`]).
/// `count` sets from which day the 10 days to pay are counted.
pub fn tax_purpose(
    cal: &NormCalendar,
    tax: &CatalogItem,
    date: NaiveDate,
    single_group: Option<u8>,
    paid: &IncomePaid,
    count: engine::calendar::PaymentCount,
) -> Result<String> {
    Ok(format!(
        "{};{} за {}",
        payment_kind(cal, &tax.code, date, single_group, count)?,
        tax.name,
        single_tax_period(&tax.code, date, single_group)
            .unwrap_or_else(|| tax_period(&tax.code, date, paid))
    ))
}

/// The tax of a tax payment; `None` if it is not chosen or not in the catalog.
pub(crate) fn tax_of(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<CatalogItem>> {
    match doc.header.read(BankPaymentOp::F.tax) {
        Ok(Some(r)) => ctx.catalog_item_opt(&r.id()),
        _ => Ok(None),
    }
}

/// The payee of the tax itself: the one supplied by the module that keeps the budget of the tax (a
/// community's local tax, [`crate::ports::budget_payee`]), otherwise the details on the tax card
/// with the account in use on the date ([`tax_payee_on`]). The card details are not used if the
/// card holds a м. Київ Treasury account and the organization is in another community
/// ([`kyiv_payee_elsewhere`]): the program does not send its taxes to the budget of Київ on its
/// own, so the accountant enters the community's account in the card.
pub(crate) fn own_payee(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    tax: &CatalogItem,
) -> Result<Option<TaxPayee>> {
    Ok(match crate::ports::budget_payee::payee(ctx, doc, tax)? {
        Some(p) => Some(p),
        None => match tax_payee_on(ctx, tax, doc.date)? {
            Some(p) if kyiv_payee_elsewhere(ctx, doc, &p)?.is_some() => None,
            p => p,
        },
    })
}

/// [`kyiv_payee_elsewhere`] for the payee on the card of `tax` (its details as entered).
fn kyiv_card_elsewhere(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    tax: &CatalogItem,
) -> Result<Option<kernel::Katottg>> {
    match tax_payee(tax)? {
        Some(p) => kyiv_payee_elsewhere(ctx, doc, &p),
        None => Ok(None),
    }
}

/// The КАТОТТГ code of the organization of `doc` when `payee` (from a tax card) is a м. Київ payee
/// and the organization is outside the city (`engine::accounting::cash::treasury`, the same
/// predicate as the organization card warning `engine.org_tax_payees_of_kyiv`). Taxes are credited
/// to the budget of the payer's community (Бюджетний кодекс, ст. 64; that the accounts follow the
/// tax address is unverified). `None` if the payee is not of Київ, or the organization is in Київ
/// or its code is unknown.
pub(crate) fn kyiv_payee_elsewhere(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    payee: &TaxPayee,
) -> Result<Option<kernel::Katottg>> {
    use engine::accounting::cash::treasury;
    // Without the set of Treasury accounts, no payee is recognized as one of Київ.
    let accounts = treasury::accounts(ctx)?;
    if !treasury::is_kyiv_payee(&accounts, &payee.code, &payee.iban) {
        return Ok(None);
    }
    match ctx.catalog_item_opt(&doc.org)? {
        Some(org) => treasury::community_outside_kyiv(&org),
        None => Ok(None),
    }
}

/// The budget classification code on a tax card (blank if not filled in).
fn budget_code(tax: &CatalogItem) -> Result<String> {
    let card = tax
        .data_draft::<engine::core_catalogs::TaxData>()
        .strict()?;
    Ok(card
        .budget_code
        .as_deref()
        .map(str::trim)
        // saturate: an unfilled code is blank, and the tax is then compared by its item
        .unwrap_or_default()
        .to_string())
}

/// Whether two taxes are paid to the same budget account: the same item, or the same budget
/// classification code (a Treasury account is opened for a code, Порядок казначейського
/// обслуговування доходів (unverified)).
fn same_budget(a: &CatalogItem, b: &CatalogItem) -> Result<bool> {
    let code = budget_code(a)?;
    Ok(a.id == b.id || (!code.is_empty() && code == budget_code(b)?))
}

/// A budget account known to belong to another tax.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OtherTax {
    /// The name of the other tax (or its budget classification code).
    pub tax: String,
    /// How it is known: «за переліком рахунків ГУ ДПС у м. Києві», «рахунок у картці податку»,
    /// «ним сплачено СР-000003 від 01.12.2026».
    pub how: String,
}

/// Whether `iban` is known to be the budget account of a tax other than `tax`. Treasury accounts
/// are opened for a budget classification code, so money paid to the PDFO account is PDFO, whatever
/// the purpose says (наказ Мінфіну № 148, розд. II п. 2: the purpose is free text; the account
/// determines the tax). It is known from, in this order:
/// * the list of the city's accounts (`engine::accounting::cash::treasury`): the account's code is
///   not the code of the tax;
/// * the card of another tax (not of the same code) that has this account as its payee;
/// * the organization's first posted «Сплата податків і зборів» to this account, if it is for
///   another tax (the account in the document, or, for a document saved before the account was
///   shown, the account on the card of its counterparty, the same counterparty as here): the tax
///   paid first owns the account, so a later mistake posted despite the warning does not turn that
///   account into another tax's.
///
/// An account that is the payee of the tax itself (`own_payee`, the card) belongs to the tax:
/// `None`. If nothing is known, `None`: the program does not guess about an account it has not
/// seen.
pub(crate) fn account_of_another_tax(
    ctx: &dyn BoundedReads,
    doc: &Document,
    tax: &CatalogItem,
    iban: &str,
) -> Result<Option<OtherTax>> {
    use engine::cash::normalize_iban;
    let n = normalize_iban(iban);
    if n.is_empty() {
        return Ok(None);
    }
    let own = own_payee(ctx, doc, tax)?;
    if own.as_ref().is_some_and(|p| normalize_iban(&p.iban) == n)
        || tax_payee(tax)?.is_some_and(|p| normalize_iban(&p.iban) == n)
    {
        return Ok(None);
    }
    // The taxes not marked for deletion: a bounded page of the catalog.
    let taxes: Vec<CatalogItem> = ctx.catalog_items_page(engine::kinds::Tax::CODE, None)?;
    // The list of the accounts of the city.
    let table = engine::accounting::cash::treasury::accounts(ctx)?;
    if let Some(a) = table.iter().find(|a| normalize_iban(&a.iban) == n) {
        // The codes of the tax: the one on its card and the one of the row that holds its own
        // account (for a FOP on the general system the levy card keeps 11011000, but it is paid to
        // the row 11011001).
        let mut own_codes = vec![budget_code(tax)?];
        if let Some(p) = &own {
            own_codes.extend(
                table
                    .iter()
                    .filter(|r| normalize_iban(&r.iban) == normalize_iban(&p.iban))
                    .map(|r| r.budget_code.clone()),
            );
        }
        if own_codes.contains(&a.budget_code) {
            return Ok(None);
        }
        let mut name = format!("код бюджетної класифікації {}", a.budget_code);
        for t in &taxes {
            if budget_code(t)? == a.budget_code {
                name = t.name.clone();
                break;
            }
        }
        return Ok(Some(OtherTax {
            tax: name,
            how: format!(
                "за переліком рахунків ГУ ДПС у м. Києві — код {}",
                a.budget_code
            ),
        }));
    }
    // The card of another tax.
    let mut another = None;
    for t in &taxes {
        if !same_budget(t, tax)? && tax_payee(t)?.is_some_and(|p| normalize_iban(&p.iban) == n) {
            another = Some(t);
            break;
        }
    }
    if let Some(t) = another {
        return Ok(Some(OtherTax {
            tax: t.name.clone(),
            how: "рахунок отримувача в картці цього податку".into(),
        }));
    }
    // Looks for a posted payment of another tax to this account among the posted payments to the
    // document's counterparty (from the index of the parties). A payment counts if the account in
    // its document is this one, or if the document has none (it was saved before the account was
    // shown) and the counterparty card holds this account. The first tax paid to the account owns
    // it: a later payment of another tax there (a mistake posted despite the warning) does not turn
    // it into another tax's account for the first tax (a profit tax paid once to the PDFO account
    // causes no warning on the next PDFO payment).
    let Some(cp) = doc.header.read(BankPaymentOp::F.counterparty)? else {
        return Ok(None);
    };
    let card_is_this = match ctx.catalog_item_opt(&cp.id())? {
        Some(c) => c
            .data_draft::<engine::core_catalogs::CounterpartyData>()
            .strict()?
            .iban
            .is_some_and(|c| normalize_iban(&c) == n),
        None => false,
    };
    let iban_key = BankRequisites::F.counterparty_iban.name();
    let mut first: Option<(Document, CatalogItem)> = None;
    for d in
        ctx.posted_documents_of_party(&doc.org, &[super::BANK_PAYMENT.code], cp.into(), None, None)?
    {
        if d.id == doc.id
            || d.deletion_mark
            || super::BANK_PAYMENT.op_of(&d)? != Some(Op::TaxPayment)
        {
            continue;
        }
        let to_this = match d.header.get(iban_key) {
            None | Some(serde_json::Value::Null) => card_is_this,
            Some(v) => v.as_str().is_some_and(|v| normalize_iban(v) == n),
        };
        if !to_this || first.as_ref().is_some_and(|(e, _)| e.date <= d.date) {
            continue;
        }
        if let Some(paid) = tax_of(ctx, &d)? {
            first = Some((d, paid));
        }
    }
    Ok(match first {
        Some((d, other)) if !same_budget(&other, tax)? => Some(OtherTax {
            tax: other.name,
            how: format!(
                "на нього сплачено документом {} від {}",
                d.number,
                kernel::format_date_ua(d.date)
            ),
        }),
        _ => None,
    })
}

/// The warnings shown while a tax payment is edited:
/// * the payee account is known to belong to another tax ([`account_of_another_tax`]), so the money
///   is credited to that tax, whatever the purpose says;
/// * the purpose entered by the accountant (not the generated one, which follows the tax) names
///   another tax and not this one, as when a copied payment keeps its text after the tax was
///   changed ([`purpose_names_another_tax`]).
pub(crate) fn warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    let Some(tax) = tax_of(ctx, doc)? else {
        return Ok(out);
    };
    // The card holds a Київ account but the organization is elsewhere, so the payee of the card is
    // not used ([`own_payee`]); without a counterparty the payment has no payee.
    if doc.header.blank_at(BankPaymentOp::F.counterparty)
        && let Some(katottg) = kyiv_card_elsewhere(ctx, doc, &tax)?
    {
        out.push(Notice::on(
            CashNotice::TaxPayeeOfKyivElsewhere,
            FieldError::new(
                BankPaymentOp::F.counterparty.name(),
                format!(
                    "У картці податку «{}» — рахунок Казначейства в м. Києві, а організація — у \
                         громаді поза м. Києвом (код за КАТОТТГ {}): програма цей рахунок не \
                         підставляє, і платіжна інструкція без отримувача не друкується. Укажіть \
                         у картці податку найменування, код і рахунок отримувача з переліку \
                         рахунків ГУ ДПС своєї області або оберіть контрагента з рахунком IBAN",
                    tax.name,
                    katottg.as_str()
                ),
            ),
        ));
    }
    let f = BankRequisites::F;
    // saturate: an unfilled detail is blank
    let iban: String = doc.header.read(f.counterparty_iban)?.unwrap_or_default();
    if let Some(other) = account_of_another_tax(ctx, doc, &tax, &iban)? {
        let hint = match own_payee(ctx, doc, &tax)? {
            Some(p)
                if engine::cash::normalize_iban(&p.iban) != engine::cash::normalize_iban(&iban) =>
            {
                format!(
                    "Рахунок «{}» у картці податку — {} ({})",
                    tax.name, p.iban, p.name
                )
            }
            _ => format!(
                "Вкажіть рахунок «{}» (перелік рахунків — на сайті ГУ ДПС своєї області) тут або в картці податку",
                tax.name
            ),
        };
        out.push(
            Notice::new(
                CashNotice::TaxAccountOfAnotherTax,
                format!(
                    "Рахунок {} — рахунок бюджету для «{}» ({}), а сплачується «{}»: кошти зарахуються в рахунок іншого податку. {hint}",
                    iban.trim(),
                    other.tax,
                    other.how,
                    tax.name
                ),
            )
            .at(f.counterparty_iban.name()),
        );
    }
    // saturate: an unfilled detail is blank
    let purpose: String = doc.header.read(f.purpose)?.unwrap_or_default();
    // saturate: an unfilled detail is blank
    let auto: String = doc.header.read(f.purpose_auto)?.unwrap_or_default();
    if purpose != auto
        && let Some(other) = purpose_names_another_tax(ctx, &tax, &purpose)?
    {
        out.push(
            Notice::new(
                CashNotice::TaxPurposeNamesAnotherTax,
                format!(
                    "Призначення платежу називає «{other}», а податок документа — «{}». Виправте текст або очистіть поле — програма заповнить його для «{}»",
                    tax.name, tax.name
                ),
            )
            .at(f.purpose.name()),
        );
    }
    Ok(out)
}

/// Whether `text` contains `word` as a whole word, ignoring case («ПДВ» is not in «ПДФО»).
fn names_word(text: &str, word: &str) -> bool {
    let text = text.to_lowercase();
    let word = word.trim().to_lowercase();
    if word.is_empty() {
        return false;
    }
    text.match_indices(&word).any(|(i, w)| {
        let before = text.get(..i).and_then(|t| t.chars().next_back());
        let after = text.get(i + w.len()..).and_then(|t| t.chars().next());
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// The name of another tax (paid to a different budget account, [`same_budget`]) that the purpose
/// `text` names without naming `tax`; `None` if the purpose names `tax` or no other tax.
pub(crate) fn purpose_names_another_tax(
    ctx: &dyn PostingReads,
    tax: &CatalogItem,
    text: &str,
) -> Result<Option<String>> {
    if text.trim().is_empty() || names_word(text, &tax.name) {
        return Ok(None);
    }
    for t in ctx.catalog_items(engine::kinds::Tax::CODE, None)? {
        // Names of two letters or fewer are too short to search for.
        if !t.deletion_mark
            && t.name.trim().chars().count() > 2
            && names_word(text, &t.name)
            && !same_budget(&t, tax)?
        {
            return Ok(Some(t.name));
        }
    }
    Ok(None)
}

/// A tax payment needs a known payee for the payment instruction (Інструкція НБУ № 163): the
/// counterparty with its account, or the payee details of the tax.
pub(crate) fn check_payee(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    tax: &CatalogItem,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let ok = match doc.header.read(BankPaymentOp::F.counterparty)? {
        Some(cp) => {
            !doc.header.blank_at(BankRequisites::F.counterparty_iban)
                || match ctx.catalog_item_opt(&cp.id())? {
                    Some(c) => c
                        .data_draft::<engine::core_catalogs::CounterpartyData>()
                        .strict()?
                        .iban
                        .is_some_and(|i| !i.trim().is_empty()),
                    None => false,
                }
        }
        // The payee of the module that keeps the budget of the tax, or the details on the tax card.
        // A card with a Київ payee while the organization is elsewhere counts too: its payee is not
        // used, and posting warns (`warnings`, `cash.tax_payee_of_kyiv_elsewhere`) instead of
        // rejecting, because a check added at writing must not reject documents written before it.
        // So the result does not depend on where the organization is, and the check does not read
        // its КАТОТТГ code: that is a detail for the forms (`protected`), which no posting reads.
        None => {
            crate::ports::budget_payee::payee(ctx, doc, tax)?.is_some()
                || crate::ports::budget_payee::payee_known(ctx, doc, tax)?
                || tax_payee(tax)?.is_some()
        }
    };
    if !ok {
        errors.push(FieldError::new(
            "counterparty",
            format!(
                "Для сплати «{}» вкажіть отримувача: контрагента (орган Казначейства чи ДПС) з \
                 рахунком IBAN або найменування, код і рахунок отримувача в довіднику податків",
                tax.name
            ),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn tax_periods() {
        let p = |s: &str| s.parse::<Period>().unwrap();
        let wages = |m: &[&str]| IncomePaid {
            wage_months: m.iter().map(|s| p(s)).collect(),
            dividends: false,
            vat_return: None,
        };
        // Salary for December paid on 05.01.2025 → December of the previous year.
        assert_eq!(
            tax_period("pdfo", d(2025, 1, 5), &wages(&["2024-12"])),
            "грудень 2024 р."
        );
        // Salary for the first half of March paid on 20.03 → March.
        assert_eq!(
            tax_period("military_levy", d(2025, 3, 20), &wages(&["2025-03"])),
            "березень 2025 р."
        );
        // The debt of October paid on 20.11 → October for the PDFO as for ESV.
        assert_eq!(
            tax_period("pdfo", d(2026, 11, 20), &wages(&["2026-10"])),
            "жовтень 2026 р."
        );
        assert_eq!(
            tax_period("esv", d(2026, 11, 20), &wages(&["2026-10"])),
            "жовтень 2026 р."
        );
        assert_eq!(
            tax_period("pdfo", d(2026, 11, 20), &wages(&["2026-10", "2026-11"])),
            "жовтень, листопад 2026 р."
        );
        assert_eq!(
            tax_period("pdfo", d(2026, 1, 5), &wages(&["2025-12", "2026-01"])),
            "грудень 2025 р., січень 2026 р."
        );
        // No payment of income on the date: the previous month for the three.
        let none = IncomePaid::default();
        assert_eq!(
            tax_period("pdfo", d(2026, 11, 25), &none),
            "жовтень 2026 р."
        );
        assert_eq!(tax_period("esv", d(2025, 3, 20), &none), "лютий 2025 р.");
        assert_eq!(tax_period("vat", d(2025, 1, 20), &none), "грудень 2024 р.");
        // The VAT of a ФОП with a quarterly period gets the period that the reader gives.
        let quarter = IncomePaid {
            vat_return: Some("I квартал 2027 р.".into()),
            ..IncomePaid::default()
        };
        assert_eq!(
            tax_period("vat", d(2027, 5, 20), &quarter),
            "I квартал 2027 р."
        );
        assert_eq!(tax_period("profit_tax", d(2025, 3, 10), &none), "2024 рік");
        // Dividends paid on 01.12 with the PDFO withheld → December.
        let dividends = IncomePaid {
            wage_months: Vec::new(),
            dividends: true,
            vat_return: None,
        };
        assert_eq!(
            tax_period("pdfo", d(2026, 12, 1), &dividends),
            "грудень 2026 р. з дивідендів, виплачених 01.12.2026"
        );
        assert_eq!(
            tax_period("military_levy", d(2026, 12, 1), &dividends),
            "грудень 2026 р. з дивідендів, виплачених 01.12.2026"
        );
        // The ESV is not charged on dividends: the previous month.
        assert_eq!(
            tax_period("esv", d(2026, 12, 1), &dividends),
            "листопад 2026 р."
        );
        // Wages of November and dividends paid on 01.12 together.
        let both = IncomePaid {
            wage_months: vec![p("2026-11")],
            dividends: true,
            vat_return: None,
        };
        assert_eq!(
            tax_period("pdfo", d(2026, 12, 1), &both),
            "листопад, грудень 2026 р., зокрема з дивідендів, виплачених 01.12.2026"
        );
    }

    /// Group 3 pays ЄП by quarters, groups 1–2 in advance for the current month.
    #[test]
    fn single_tax_periods() {
        let p = |c, date, g| single_tax_period(c, date, g);
        assert_eq!(
            p("single_tax_fop", d(2026, 8, 19), Some(3)).as_deref(),
            Some("II квартал 2026 р.")
        );
        assert_eq!(
            p("military_levy_fop", d(2026, 2, 19), Some(3)).as_deref(),
            Some("IV квартал 2025 р.")
        );
        assert_eq!(
            p("single_tax_fop", d(2026, 8, 19), Some(2)).as_deref(),
            Some("серпень 2026 р.")
        );
        assert_eq!(
            p("esv_self", d(2026, 10, 19), Some(2)).as_deref(),
            Some("III квартал 2026 р.")
        );
        assert_eq!(
            p("esv_self", d(2026, 5, 19), Some(2)).as_deref(),
            Some("I квартал 2026 р.")
        );
        assert_eq!(p("single_tax_fop", d(2026, 8, 19), None), None);
        assert_eq!(p("pdfo", d(2026, 8, 19), Some(3)), None);
    }

    /// A payment after the deadline repays a tax debt and gets code 140 (наказ № 148, додаток 1;
    /// розд. II п. 2, приклади 5–6).
    #[test]
    fn payment_kind_after_the_deadline() {
        use engine::calendar::PaymentCount;
        let cal = NormCalendar::builtin();
        let k = |c, date, g| payment_kind(&cal, c, date, g, PaymentCount::FromUnmoved).unwrap();
        // ЄП 3 групи за II квартал: 30.06 + 40 = 09.08 (нд), + 10 = 19.08.2026
        assert_eq!(
            single_tax_deadline(
                &cal,
                "single_tax_fop",
                d(2026, 8, 19),
                Some(3),
                PaymentCount::FromUnmoved
            )
            .unwrap(),
            Some(d(2026, 8, 19))
        );
        // Option (б): counted from the moved 10.08, the payment is due by 20.08.2026, so one made
        // on 20.08 is on time.
        assert_eq!(
            payment_kind(
                &cal,
                "single_tax_fop",
                d(2026, 8, 20),
                Some(3),
                PaymentCount::FromMoved
            )
            .unwrap(),
            "101"
        );
        assert_eq!(k("single_tax_fop", d(2026, 8, 19), Some(3)), "101");
        assert_eq!(k("single_tax_fop", d(2026, 8, 20), Some(3)), "140");
        assert_eq!(k("military_levy_legal", d(2026, 9, 1), Some(3)), "140");
        // Quarter III is due by 19.11.2026; quarter IV of 2025 by 19.02.2026.
        assert_eq!(k("single_tax_fop", d(2026, 11, 19), Some(3)), "101");
        assert_eq!(k("single_tax_fop", d(2026, 11, 20), Some(3)), "140");
        assert_eq!(k("single_tax_fop", d(2026, 2, 19), Some(3)), "101");
        assert_eq!(k("single_tax_fop", d(2026, 2, 20), Some(3)), "140");
        // 1–2 групи: авансом до 20 числа поточного місяця (п. 295.1 ПКУ)
        assert_eq!(k("single_tax_fop", d(2026, 8, 20), Some(2)), "101");
        assert_eq!(k("military_levy_fop", d(2026, 8, 21), Some(1)), "140");
        // ЄСВ за себе for quarter III is due by 19.10.2026 (Monday); for quarter I, 19.04 is a
        // Sunday, so the due date is 20.04.
        assert_eq!(k("esv_self", d(2026, 10, 19), Some(3)), "101");
        assert_eq!(k("esv_self", d(2026, 10, 20), Some(3)), "140");
        assert_eq!(k("esv_self", d(2026, 4, 20), Some(2)), "101");
        assert_eq!(k("esv_self", d(2026, 4, 21), Some(2)), "140");
        // Other taxes, and a payer not on the single tax, get 101.
        assert_eq!(k("pdfo", d(2026, 12, 31), Some(3)), "101");
        assert_eq!(k("single_tax_fop", d(2026, 12, 31), None), "101");
    }
}
