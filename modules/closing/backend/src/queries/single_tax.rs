//! The settlements of a Дія Сіті resident with single tax payers for a year, and the limit of 20 %
//! of the expenses «від будь-якої діяльності». One function serves both rules of the Tax Code that
//! measure them:
//! * пп. 140.5.17 ПКУ (a resident on the general conditions): «на суму вартості майна, робіт,
//!   послуг (крім роялті), придбаного (придбаних) … у платників єдиного податку протягом
//!   податкового (звітного) року, в розмірі, що перевищує 20 відсотків суми витрат від будь-якої
//!   діяльності, визначених за показниками Звіту про фінансові результати … за попередній річний
//!   звітний період»: the **purchases** ([`SingleTaxSettlements::purchases`], РІ 3.1.15);
//! * пп. 141.9¹.2.12, 135.2.1.15 ПКУ (a resident on the special conditions): «коштів та/або
//!   вартості майна (крім податку на додану вартість, якщо він застосовується), виплачених
//!   (переданого) у зв'язку з придбанням майна, робіт, послуг (крім роялті) у платників єдиного
//!   податку протягом податкового (звітного) року в розмірі, що перевищує 20 відсотків суми витрат
//!   …»: the **payments** ([`SingleTaxSettlements::payments`], рядок 33 додатка ДІЯ).
//!
//! The expenses «від будь-якої діяльності» are those of «операційною, фінансовою та інвестиційною
//! діяльністю» (абз. 1 of both): line 2285 of form 2-м without the profit tax 2300. They are the
//! previous year's figure from the single provider ([`engine::year_frame::prior_year::figure`]: the
//! ledger, the comparatives of the statements or a value entered, with its source). An unknown
//! figure is never read as «zero, so a new resident»: only a legal entity «зареєстровані протягом
//! звітного (податкового) року (новостворені)» (абз. 2 of both) takes the expenses of the current
//! year, by the date of its state registration on the organization card (`stateRegistrationDate`).
//! A figure the program does not know leaves the limit unknown and says so
//! ([`ExpensesBasis::Unknown`]).

use chrono::{Datelike, NaiveDate};
use engine::acc;
use engine::core_catalogs::{CounterpartyData, CounterpartyTaxSystem, OrganizationData};
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::{Kind, TypedRow};
use engine::year_frame::{PriorColumn, YearFrame, prior_year};
use kernel::{PriorYearSource, Rounding, Share};
use serde::Serialize;

use crate::domain::format::money;
use crate::ports::income_statement;

/// Settlement accounts of the purchases from suppliers (Інструкція № 291: 63, 685).
const PURCHASE_ACCOUNTS: &[&str] = &[
    engine::acc::SUPPLIERS_GROUP.code(),
    engine::acc::OTHER_CREDITORS.code(),
];
/// Prepayments issued to a supplier (Інструкція № 291: 371) are payments too.
const PREPAYMENTS: &str = acc::ADVANCES_ISSUED.code();
/// Corresponding accounts of a credit of 63 / 685 that are not the value of a purchase: cash (a
/// refund from the supplier), the tax credit of VAT (641, 644: the value is taken without VAT (а)),
/// the settlements themselves and the opening balances (00: a debt of the previous year, not a
/// purchase of this one).
const NOT_PURCHASE_CORR: &[&str] = &[
    engine::acc::OPENING_BALANCES.code(),
    engine::acc::CASH.code(),
    engine::acc::BANK_ACCOUNTS.code(),
    engine::acc::OTHER_FUNDS.code(),
    engine::acc::TAXES.code(),
    engine::acc::TAX_CREDIT.code(),
    engine::acc::SUPPLIERS_GROUP.code(),
    engine::acc::OTHER_CREDITORS.code(),
    engine::acc::OTHER_DEBTORS_GROUP.code(),
];
/// Corresponding accounts of a debit of 63 / 685 / 371 that pay the supplier: cash and the
/// bank (пп. 137.10.4.1 ПКУ).
const PAYMENT_CORR: &[&str] = &[
    engine::acc::CASH.code(),
    engine::acc::BANK_ACCOUNTS.code(),
    engine::acc::OTHER_FUNDS.code(),
];
/// The tax credit of VAT among the purchases (641, 644): the VAT of a supplier on the single tax
/// who is a VAT payer.
const VAT_CORR: &[&str] = &[engine::acc::TAXES.code(), engine::acc::TAX_CREDIT.code()];

/// The settlements with the payers of the single tax for a period.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SingleTaxSettlements {
    /// The value of the purchases without VAT (Кт 63, 685 against anything but cash, VAT, the
    /// settlements and the opening balances).
    pub purchases: Amount,
    /// The payments without VAT (Дт 63, 685, 371 against cash; for a supplier with VAT in its
    /// purchases, the payment less its share of VAT, a provisional decision).
    pub payments: Amount,
    /// The VAT taken out of the payments by that estimate.
    pub payments_vat: Amount,
}

/// The settlements of `org` with the counterparties whose card says «єдиний податок» (any group)
/// for `from..=to`. The program does not tell apart the status of the supplier on the date of a
/// prepayment (абз. 3) or the royalties (Обмеження).
pub fn settlements(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<SingleTaxSettlements> {
    #[derive(Default)]
    struct Party {
        purchases: Amount,
        vat: Amount,
        payments: Amount,
    }
    let mut single: std::collections::HashMap<String, bool> = std::collections::HashMap::new();
    let mut parties: std::collections::BTreeMap<String, Party> = std::collections::BTreeMap::new();
    let mut is_single = |cp: &str| -> Result<bool> {
        if let Some(v) = single.get(cp) {
            return Ok(*v);
        }
        // The subconto of 631 / 632 / 371 is a counterparty id (the chart): a damaged one is an
        // error of the books, as a failed read of the card.
        let id = Id::parse(cp).map_err(|e| {
            Error::internal(format!(
                "аналітика «Контрагенти» — «{cp}», а не код контрагента: {e}"
            ))
        })?;
        let v = match ctx.catalog_item_opt(&id)? {
            Some(i) => is_single_tax(&i)?,
            None => false,
        };
        single.insert(cp.to_string(), v);
        Ok(v)
    };
    let accounts = PURCHASE_ACCOUNTS
        .iter()
        .chain(std::iter::once(&PREPAYMENTS));
    for account in accounts {
        if ctx.account(account)?.is_none() {
            continue;
        }
        let q = engine::gl::CorrQuery::new(account, from, to).by_subconto(1);
        for r in ctx.corr_turnovers_by_subconto(org, &q)? {
            let Some(cp) = r.sub[0].clone() else { continue };
            if r.corr.is_empty() || !is_single(&cp)? {
                continue;
            }
            let p = parties.entry(cp).or_default();
            let starts = |list: &[&str]| list.iter().any(|c| r.corr.starts_with(c));
            if starts(PAYMENT_CORR) {
                p.payments += r.dr - r.cr;
            }
            if *account == PREPAYMENTS {
                continue;
            }
            if starts(VAT_CORR) {
                p.vat += r.cr - r.dr;
            } else if !starts(NOT_PURCHASE_CORR) {
                p.purchases += r.cr - r.dr;
            }
        }
    }
    let mut out = SingleTaxSettlements::default();
    for p in parties.values() {
        out.purchases += p.purchases;
        // «крім податку на додану вартість, якщо він застосовується» (пп. 135.2.1.15): the payment
        // to a supplier who charged VAT is taken without its share of VAT, which is the share of
        // the VAT in what was bought from them in the period (unverified; the payment may settle a
        // purchase of another period).
        let gross = p.purchases + p.vat;
        let vat_share = (p.vat > Amount::ZERO && gross > p.vat)
            .then(|| Share::of(p.vat.exact(), gross.exact()))
            .flatten()
            .and_then(std::result::Result::ok);
        let vat = match vat_share {
            Some(share) => p.payments.part(share, Rounding::Kopeck),
            None => Amount::ZERO,
        };
        out.payments += p.payments - vat;
        out.payments_vat += vat;
    }
    Ok(out)
}

/// The counterparty is a payer of the single tax by its card (any group).
fn is_single_tax(card: &CatalogItem) -> Result<bool> {
    Ok(
        match card.data_draft::<CounterpartyData>().strict()?.tax_system {
            Some(
                CounterpartyTaxSystem::Single1
                | CounterpartyTaxSystem::Single2
                | CounterpartyTaxSystem::Single3
                | CounterpartyTaxSystem::Single4,
            ) => true,
            Some(CounterpartyTaxSystem::Unknown | CounterpartyTaxSystem::General) | None => false,
        },
    )
}

/// Where the expenses the limit is measured against come from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ClosingSingleTaxExpensesBasis")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExpensesBasis {
    /// The expenses of the previous year from the ledger (the program has that year).
    Ledger,
    /// The expenses of the previous year from the comparatives of the statements.
    Comparatives,
    /// The expenses of the previous year entered over the ledger (the comparatives entered while
    /// the program has that year).
    Entered,
    /// A legal entity registered within the year (абз. 2): the expenses of the current year.
    CurrentYear,
    /// The program does not know the expenses of the previous year: the limit is unknown.
    #[default]
    Unknown,
}

impl ExpensesBasis {
    fn of(source: PriorYearSource) -> ExpensesBasis {
        match source {
            PriorYearSource::Ledger => ExpensesBasis::Ledger,
            PriorYearSource::Comparatives => ExpensesBasis::Comparatives,
            PriorYearSource::Entered => ExpensesBasis::Entered,
        }
    }

    /// The source after «від»: «витрат 2025 року з обліку», «витрат 2025 року з порівняльних
    /// показників звіту про фінансові результати».
    pub fn text(self, year: i32) -> String {
        let prev = year - 1;
        match self {
            ExpensesBasis::Ledger => format!("витрат {prev} року з обліку"),
            ExpensesBasis::Comparatives => format!(
                "витрат {prev} року з порівняльних показників звіту про фінансові результати"
            ),
            ExpensesBasis::Entered => format!(
                "витрат {prev} року з введених порівняльних показників звіту про фінансові результати"
            ),
            ExpensesBasis::CurrentYear => format!(
                "витрат {year} року: підприємство зареєстроване в {year} році (новостворене)"
            ),
            ExpensesBasis::Unknown => format!("витрат {prev} року, яких у програмі немає"),
        }
    }
}

/// The limit of 20 % for a year to date.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SingleTaxLimit {
    pub share: Share,
    /// The expenses «від будь-якої діяльності» (line 2285 of form 2-м); `None` if unknown.
    pub expenses: Option<Amount>,
    pub basis: ExpensesBasis,
    /// `expenses × share`, or `None` if unknown.
    pub limit: Option<Amount>,
}

impl SingleTaxLimit {
    /// The excess of `amount` over the limit. An unknown limit gives no excess (the step and the
    /// return report that the limit is unknown: [`SingleTaxLimit::unknown_text`]).
    pub fn excess(&self, amount: Amount) -> Amount {
        match self.limit {
            Some(l) => (amount - l).max_of(Amount::ZERO),
            // unknown: the step and the return warn ([`SingleTaxLimit::unknown_text`])
            None => Amount::ZERO,
        }
    }

    /// The text about an unknown limit; `None` if the limit is known.
    pub fn unknown_text(&self, year: i32, amount: Amount, what: &str) -> Option<String> {
        (self.limit.is_none() && amount > Amount::ZERO).then(|| {
            format!(
                "Межу 20 % для {what} у платників єдиного податку ({}) не визначено: витрати {} року невідомі — облік у програмі за {} рік не ведеться, порівняльних показників форми № 2 немає. Перевищення не враховано. Введіть показники звіту про фінансові результати за {} рік («Фінансова звітність» → «Порівняльні показники»), а для підприємства, зареєстрованого в {year} році, — дату державної реєстрації в картці організації",
                money(amount),
                year - 1,
                year - 1,
                year - 1,
            )
        })
    }
}

/// The limit for the year of `to` with `share`: the expenses of the previous year, or of the
/// year to `to` for a legal entity registered in that year (see the module).
pub fn limit(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    share: Share,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<SingleTaxLimit> {
    let year = kernel::Year::of(to);
    // Only the date of the state registration is read: another field of the card is not judged.
    let registered = ctx
        .catalog_item_of(Organization::CODE, org)?
        .data
        .read(OrganizationData::F.state_registration_date)?;
    let (expenses, basis) = if registered.is_some_and(|d| d.year() == year.get()) {
        (
            Some(income_statement::totals(ctx, org, from, to)?.expenses),
            ExpensesBasis::CurrentYear,
        )
    } else {
        let frame = YearFrame::of(ctx, org, year)?;
        match prior_year::figure(
            ctx,
            &frame,
            "2-м",
            PriorColumn::PreviousYear,
            "2285",
            year.last_day(),
        )? {
            Some(f) => (Some(f.amount()), ExpensesBasis::of(f.source())),
            None => (None, ExpensesBasis::Unknown),
        }
    };
    Ok(SingleTaxLimit {
        share,
        expenses,
        basis,
        limit: expenses.map(|e| e.part(share, Rounding::Kopeck)),
    })
}

/// The base of пп. 141.9¹.2.12 ПКУ of a resident on the special conditions for its part of the year
/// up to `to` (рядок 33 додатка ДІЯ): the payments to single tax payers above the limit, and what
/// the «Операція з виведення капіталу» documents of that kind declared.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SingleTaxPaymentsBase {
    /// The first day of the part of the year on the special conditions.
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// The payments without VAT to the payers of the single tax.
    pub payments: Amount,
    /// The VAT taken out of the payments (an estimate).
    pub payments_vat: Amount,
    /// The day the books start when it is after `from` (the first day of the part of the year):
    /// payments before that day are not in the program.
    pub books_from: Option<NaiveDate>,
    pub limit: SingleTaxLimit,
    /// `max(0, payments − limit)`: the base the ledger gives (zero when the limit is unknown).
    pub excess: Amount,
    /// The base of the documents of the kind «Оплата платникам єдиного податку понад 20 %»
    /// for the same days.
    pub declared: Amount,
}

impl SingleTaxPaymentsBase {
    /// The base still to be declared: `excess − declared` (negative if more is declared than the
    /// ledger gives).
    pub fn remaining(&self) -> Amount {
        self.excess - self.declared
    }

    /// The text of the computation (the step, the return).
    pub fn text(&self) -> String {
        let year = self.to.year();
        let limit = match (self.limit.limit, self.limit.expenses) {
            (Some(l), Some(e)) => format!(
                "межа {} від {} ({}) = {}",
                self.limit.share.format_ua(),
                self.limit.basis.text(year),
                money(e),
                money(l)
            ),
            _ => format!("межу не визначено: немає {}", self.limit.basis.text(year)),
        };
        // «крім податку на додану вартість» (пп. 135.2.1.15): the VAT taken out of a payment is an
        // estimate, the share of VAT in what was bought from that supplier.
        let vat = if self.payments_vat.is_zero() {
            String::new()
        } else {
            format!(
                " (без ПДВ {} — оцінка: частка ПДВ у придбаному в постачальника — платника ПДВ, тимчасове рішення, правило уточнюється; ДПС відносить «крім ПДВ» до вартості майна, а не до коштів (ЗІР, категорія 102.24, № 44208), — тоді база більша на цю суму)",
                money(self.payments_vat)
            )
        };
        let start = match self.books_from {
            Some(d) => format!(
                "; облік у програмі ведеться з {}: оплати до цієї дати не враховано — база може бути заниженою",
                kernel::format_date_ua(d)
            ),
            None => String::new(),
        };
        format!(
            "Оплата платникам єдиного податку з {} по {}: {}{vat}; {limit}; перевищення (база рядка 33 додатка ДІЯ, пп. 141.9¹.2.12 ПКУ) — {}; задекларовано операціями з виведення капіталу — {}{start}",
            kernel::format_date_ua(self.from),
            kernel::format_date_ua(self.to),
            money(self.payments),
            money(self.excess),
            money(self.declared)
        )
    }

    /// A warning when the documents declare a base other than the ledger gives, or when the limit
    /// is unknown. `None` if they agree.
    pub fn warning(&self) -> Option<String> {
        if let Some(text) =
            self.limit
                .unknown_text(self.to.year(), self.payments, "оплат (пп. 141.9¹.2.12 ПКУ)")
        {
            return Some(text);
        }
        let rest = self.remaining();
        if rest.is_zero() {
            return None;
        }
        Some(if rest > Amount::ZERO {
            format!(
                "За обліком база пп. 141.9¹.2.12 ПКУ більша за задекларовану на {}: оформіть «Операцію з виведення капіталу (Дія Сіті)» виду «Оплата платникам єдиного податку понад 20 % витрат попереднього року» — порожню базу заповнить програма",
                money(rest)
            )
        } else {
            format!(
                "Операціями виду «Оплата платникам єдиного податку понад 20 % витрат попереднього року» задекларовано на {} більше, ніж дає облік: перевірте оплати й ознаку «єдиний податок» у картках контрагентів",
                money(rest.abs())
            )
        })
    }
}

/// The base of пп. 141.9¹.2.12 for the part of the year on the special conditions that contains
/// `to`, up to `to`. `None` if the organization is not a resident on the special conditions on
/// `to`, or the rule is not in force.
pub fn payments_base(
    ctx: &dyn PostingReads,
    org: &Id,
    to: NaiveDate,
) -> Result<Option<SingleTaxPaymentsBase>> {
    use crate::model::norms::SINGLE_TAX_PAYMENTS_SHARE;
    use crate::queries::capital_tax::{WithdrawalKind, kind_totals, regime_period_of};
    let Some((share, _)) = SINGLE_TAX_PAYMENTS_SHARE.version(ctx, to)? else {
        return Ok(None);
    };
    let part = regime_period_of(ctx, org, to)?;
    if !part.special || !ctx.tax_regime(org, to)?.special_conditions() {
        return Ok(None);
    }
    let from = part.from;
    let paid = settlements(ctx, org, from, to)?;
    let payments = paid.payments;
    let limit = limit(ctx, org, share, from, to)?;
    let books_from = books_after(ctx, org, from)?;
    let excess = limit.excess(payments);
    let declared = kind_totals(ctx, org, from, to)?
        .iter()
        .filter(|k| k.kind() == WithdrawalKind::SingleTaxPaymentsExcess)
        .map(|k| k.base)
        .sum();
    Ok(Some(SingleTaxPaymentsBase {
        from,
        to,
        payments,
        payments_vat: paid.payments_vat,
        books_from,
        limit,
        excess,
        declared,
    }))
}

/// The first day of the books if it is after `from` in the same year, else `None`. Then the books
/// started mid-year: the purchases and payments before that day are not in the program, so РІ
/// 3.1.15 and рядок 33 may be understated.
pub fn books_after(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    from: NaiveDate,
) -> Result<Option<NaiveDate>> {
    let frame = YearFrame::of(ctx, org, kernel::Year::of(from))?;
    let books = frame.books_from();
    Ok((books > from).then_some(books))
}
