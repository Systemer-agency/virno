//! Compensating tax liabilities for purchases used in supplies that are not an object of VAT.
//!
//! **Basis.** пп. «а» п. 198.5 ПКУ: a payer charges tax liabilities as on a supply when goods or
//! services whose VAT was included in the tax credit are used «в операціях, що не є об'єктом
//! оподаткування … або місце постачання яких розташоване за межами митної території України»; it
//! draws up a consolidated tax invoice by the end of the month (code 1, reason type 08, Порядок
//! № 1307, п. 11). A purchase used partly in taxable supplies is distributed by the share of
//! п. 199.1 ПКУ: the liabilities are the VAT of the purchase × (100 % − the share of the taxable
//! supplies), consolidated tax invoice code 2.
//!
//! **What chekchek does.** «Вхідна податкова накладна» has the field [`USAGE_FIELD`]:
//!
//! * `NOT_OBJECT`: used only in supplies that are not an object (п. 198.5 «а»); the liabilities are
//!   the whole VAT of the invoice;
//! * `MIXED`: used in taxable supplies and in supplies that are not an object or are exempt
//!   (ст. 199); the liabilities are VAT × (100 − share) / 100, the share by [`taxable_share`].
//!
//! The liabilities of ст. 199 of a purchase of non-current assets are a part of their initial cost
//! (НП(С)БО 7 п. 8, [`capitalized`]). Otherwise the posting books Dt 949 (expense item
//! [`EXPENSE_ITEM`]) Ct 641 for the liabilities, and in both cases a `vat_events` movement
//! (`direction = OUT`, event `NOT_OBJECT_USE` / `PARTIAL_USE`); «Сформувати ПН» draws up the
//! consolidated tax invoice of type 08 (code 1 / 2) on the last day of the month (line 4.1–4.3 of
//! the return). The liabilities of ст. 199 of a payer with both kinds of untaxed supplies go to two
//! of them — type 09 for the exempt supplies and type 08 for those that are not an object (Порядок
//! № 1307 п. 11) — in proportion to the untaxed volumes of each kind of the period of the share
//! ([`untaxed_kinds`]); one kind only — one tax invoice of its type.
//!
//! **Temporary decision «(перевірити)».** The share of ст. 199 counts the supplies that are not an
//! object of VAT (line 5 without 5.1) as untaxed in the denominator together with the exempt ones,
//! rounded to 2 decimals of a percent. The share is that of the previous calendar year (п. 199.2
//! ПКУ), taken from the database or, when the database has no supplies of that year, entered in the
//! wizard or the accounting policy. A payer without untaxed supplies in the previous year and a new
//! payer take the first month of the year with untaxed supplies declared, for the rest of the year
//! (п. 199.3 ПКУ). The volumes are columns 4 and 5 of table 1 of Д5 (J0215726): the adjustments of
//! line 7.1 count. The annual recalculation of п. 199.4 ПКУ is the document «Річний перерахунок
//! частки ПДВ» ([`crate::vat_return::share_recalc`]).

pub mod capitalized;

use std::collections::BTreeMap;

use engine::prelude::*;

use engine::acc;
use engine::accounting::registers::vat_events::{VatDirection, VatEventKind, VatEventRecord};
use engine::kinds::ExpenseItem;
use engine::posting::memo::{CallMemo, remember};
use engine::typed::{Kind, Ref, RegisterRecord, TypedRow};
use engine::vat::VatRate;
use kernel::{Percent, Rounding, VatCreditCoef, Year};

use crate::invoices::documents::incoming_tax_invoice::IncomingTaxInvoiceHeader;
use crate::model::codes::CreditUsage;
use crate::vat_return::domain::lines::{
    L1_1, L1_2, L1_3, L2_1, L2_2, L2_3_1, L2_3_2, L2_3_3, L3, L5, L5_1, L7_1, Line,
};
use crate::vat_return::queries::declaration;

/// Header field of `vat.incoming_tax_invoice`: how the purchase is used.
pub const USAGE_FIELD: &str = "creditUsage";
/// The values of [`USAGE_FIELD`]; empty means use in taxable supplies.
pub const USAGES: &[(&str, &str)] = CreditUsage::OPTIONS;
pub const NOT_OBJECT: &str = CreditUsage::NotObject.code();
pub const MIXED: &str = CreditUsage::Mixed.code();
pub const EXEMPT: &str = CreditUsage::Exempt.code();

/// The tax-credit documents of a purchase that have [`USAGE_FIELD`]: the registration of a
/// supplier's tax invoice (line 10 of the return) and the tax invoice of type 14 of the recipient
/// of a nonresident's services (line 13, п. 198.1 «в», 208.2 ПКУ). Пп. «а» п. 198.5 and п. 199.1
/// ПКУ cover every purchase whose VAT «був включений до складу податкового кредиту», regardless of
/// the document that gave the credit (for example, the SaaS of a nonresident used for the export of
/// services as much as the rent). The customs declarations of import (line 11, the module `trade`)
/// do not have it yet; `engine/docs/help/12-vat.md` lists this limitation.
pub const CREDIT_DOCUMENTS: &[&str] = &[
    crate::invoices::documents::INCOMING,
    crate::invoices::documents::TAX_INVOICE,
];

/// The label of the field [`USAGE_FIELD`] «Використання придбання» of a document of
/// [`CREDIT_DOCUMENTS`] (a [`CreditUsage`] in their headers).
pub const USAGE_LABEL: &str = "Використання придбання";
/// The hint of the field [`USAGE_FIELD`].
pub const USAGE_HINT: &str = "Порожнє — лише в оподатковуваних операціях, податковий кредит повністю. Для операцій, що не є об'єктом оподаткування (послуги з місцем постачання за межами України, пп. «а» п. 198.5 ПКУ), або змішаного використання (оренда офісу, зв'язок, програмне забезпечення компанії з експортом послуг — ст. 199 ПКУ) нараховуються ПЗ за п. 198.5, 199.1 ПКУ: Дт 949 Кт 641 (ПДВ; за схемою витрат «Класи 8 і 9» — Дт 84 Кт 641 з подальшим списанням на 949), «Сформувати ПН» складає зведену ПН типу 08 (для звільнених операцій — 09; якщо є і ті, і ті — дві ПН) останнім днем місяця";

/// Warns about a document of the tax credit without [`USAGE_FIELD`] in an organization with untaxed
/// supplies: the share of ст. 199 ПКУ on its date is below 100 % (by the supplies of the previous
/// year, the entered share, or the first period of the year with untaxed supplies:
/// [`taxable_share`]). A blank use means «only in taxable supplies» and keeps the whole credit. A
/// general-purpose purchase (the rent, the software of the company) also serves the untaxed
/// supplies and is distributed under ст. 199 ПКУ. The program cannot know how a purchase is used,
/// so it asks rather than decides. `None` if there are no untaxed supplies or the use is chosen.
pub fn unmarked_use_warning(ctx: &dyn PostingReads, doc: &Document) -> Result<Option<String>> {
    if !doc
        .header
        .blank_at(IncomingTaxInvoiceHeader::F.credit_usage)
    {
        return Ok(None);
    }
    let Some(share) = taxable_share(ctx, &doc.org, doc.date)? else {
        return Ok(None);
    };
    if share.percent >= VatCreditCoef::HUNDRED {
        return Ok(None);
    }
    let year = chrono::Datelike::year(&doc.date);
    let basis = match share.source {
        ShareSource::PreviousYear => format!("за {} рік, п. 199.2 ПКУ", year - 1),
        ShareSource::Entered => format!(
            "за {} рік, введено в обліковій політиці, п. 199.2 ПКУ",
            year - 1
        ),
        ShareSource::FirstUntaxedPeriod | ShareSource::PurchaseMonth => {
            format!("за першим місяцем {year} року з такими операціями, п. 199.3 ПКУ")
        }
    };
    Ok(Some(format!(
        "Організація має операції, що не є об'єктом оподаткування або звільнені: частка оподатковуваних операцій — {} % ({basis}). «Використання придбання» не вказано — податковий кредит лишається повністю, як за придбанням лише для оподатковуваних операцій. Якщо придбання загального призначення (оренда, зв'язок, програмне забезпечення, обладнання) використовується й у неоподатковуваних операціях, оберіть «Частково в оподатковуваних операціях»: ПЗ за п. 199.1 ПКУ — {} % ПДВ; якщо лише в них — «Лише в операціях, що не є об'єктом оподаткування» (пп. «а» п. 198.5 ПКУ)",
        ua_percent(share.percent),
        ua_percent(untaxed_part(share.percent))
    )))
}

/// Expense item of the compensating liabilities (account 949).
pub const EXPENSE_ITEM: &str = engine::vat::conditional::COMPENSATING_ITEM;

/// `vat_events` event of the use in supplies that are not an object (code 1).
pub const EVENT_NOT_OBJECT: &str = VatEventKind::NotObjectUse.code();
/// `vat_events` event of the partial use of ст. 199 (code 2).
pub const EVENT_PARTIAL: &str = VatEventKind::PartialUse.code();

/// The lines of the return whose column A makes up the taxable volume of the share of ст. 199 ПКУ.
/// This is column 5 of table 1 of Д5 (J0215726, наказ № 21 у ред. наказу № 400): «сума значень
/// рядків 1.1, 1.2, 1.3, 2.1, 2.3.1, 2.3.2, 2.3.3, 3, 7.1, 7.2.1, 7.2.2 та 7.2.3 колонки А
/// декларації». The program has no lines 7.2.x (the adjustments of the export of separate goods),
/// so they are zero. The adjustments of line 7.1 count (by the form of Д5).
pub const TAXABLE_LINES: &[Line] = &[L1_1, L1_2, L1_3, L2_1, L2_3_1, L2_3_2, L2_3_3, L3, L7_1];
/// The lines that the total volume (column 4 of table 1 of Д5) adds to [`TAXABLE_LINES`]: line 2.2
/// (the exempt export) and line 5 (exempt and not an object of VAT; the form names line 5 in the
/// denominator).
pub const UNTAXED_LINES: &[Line] = &[L2_2, L5];

/// Volumes of supplies of the books, `(taxable, untaxed)`, with kopecks: taxable — lines
/// [`TAXABLE_LINES`] of the return (the zero rate is taxable, п. 199.1 ПКУ), untaxed — line 5
/// (exempt and not an object of VAT, unverified).
pub fn volumes(ctx: &dyn PostingReads, org: &Id, periods: &[Period]) -> Result<(Amount, Amount)> {
    let (mut taxed, mut untaxed) = (Amount::ZERO, Amount::ZERO);
    for p in periods {
        let (t, u) = month_volumes(ctx, org, *p)?;
        taxed += t;
        untaxed += u;
    }
    Ok((taxed, untaxed))
}

/// The key of [`month_volumes`] in the memo of the call: the organization and the month.
#[derive(Hash, PartialEq, Eq)]
struct VolumesKey(Id, Period);

/// [`volumes`] of one month: the supply side of that month's return
/// ([`declaration::supply_figures`], the same function the return builds its lines with, so the
/// share and the return cannot differ). It does a bounded read of the month instead of an aggregate
/// over the books, which a posting may not read (the share is written into the movements of the
/// purchase). Computed once per pass of the memo of the call (`engine::posting::memo`), because the
/// share of every purchase of a year reads the same twelve months.
fn month_volumes(ctx: &dyn PostingReads, org: &Id, p: Period) -> Result<(Amount, Amount)> {
    remember(ctx, VolumesKey(*org, p), || {
        let f = declaration::supply_figures(ctx, org, p)?;
        let (mut taxed, mut untaxed) = (Amount::ZERO, Amount::ZERO);
        for line in TAXABLE_LINES {
            taxed += f.exact(line).0;
        }
        for line in UNTAXED_LINES {
            untaxed += f.exact(line).0;
        }
        Ok((taxed, untaxed))
    })
}

/// The untaxed volumes ([`UNTAXED_LINES`]) by the kind of the supplies: Порядок № 1307 п. 11 wants
/// a consolidated tax invoice of its own for the supplies that are not an object of VAT (type 08)
/// and for the exempt ones (type 09), and the one amount of the liabilities of п. 199.1 ПКУ is
/// divided between the two in proportion to these volumes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UntaxedKinds {
    /// The exempt supplies: line 5.1 and the exempt export of line 2.2.
    pub exempt: Amount,
    /// The supplies that are not an object of VAT: line 5 less line 5.1.
    pub not_object: Amount,
    /// The volumes are not of the period of the share: the share of the previous year is entered
    /// and the base has no untaxed supplies of that year ([`untaxed_kinds`]).
    pub other_period: bool,
}

impl UntaxedKinds {
    /// The volumes of `periods`.
    pub fn of_periods(ctx: &dyn PostingReads, org: &Id, periods: &[Period]) -> Result<Self> {
        let mut out = UntaxedKinds::default();
        for p in periods {
            let m = month_kinds(ctx, org, *p)?;
            out.exempt += m.exempt;
            out.not_object += m.not_object;
        }
        // A kind the adjustments of the period outweigh takes no part.
        out.exempt = out.exempt.max_of(Amount::ZERO);
        out.not_object = out.not_object.max_of(Amount::ZERO);
        Ok(out)
    }

    pub fn total(&self) -> Amount {
        self.exempt + self.not_object
    }

    /// Whether the volumes are of both kinds.
    pub fn both(&self) -> bool {
        self.exempt.is_positive() && self.not_object.is_positive()
    }

    /// The part of `vat` of the exempt supplies, to the kopeck; the rest is of the supplies that
    /// are not an object. Without the volumes the whole is of the latter.
    pub fn exempt_part(&self, vat: Amount) -> Amount {
        if self.total().is_zero() {
            return Amount::ZERO;
        }
        kernel::Exact::new(vat.decimal() * self.exempt.decimal() / self.total().decimal())
            .round(Rounding::Kopeck)
    }

    /// [`Self::exempt_part`] of the VAT and of the base that goes with it: `(base, vat)`.
    pub fn exempt_sums(&self, base: Amount, vat: Amount) -> (Amount, Amount) {
        let part = self.exempt_part(vat);
        let of_base = if vat.is_zero() {
            self.exempt_part(base)
        } else {
            kernel::Exact::new(base.decimal() * part.decimal() / vat.decimal())
                .round(Rounding::Kopeck)
        };
        (of_base, part)
    }
}

/// The key of [`month_kinds`] in the memo of the call: the organization and the month.
#[derive(Hash, PartialEq, Eq)]
struct KindsKey(Id, Period);

/// [`UntaxedKinds`] of one month, signed; by the lines [`volumes`] reads.
fn month_kinds(ctx: &dyn PostingReads, org: &Id, p: Period) -> Result<UntaxedKinds> {
    remember(ctx, KindsKey(*org, p), || {
        let f = declaration::supply_figures(ctx, org, p)?;
        let of_line_5 = f.exact(&L5_1).0;
        Ok(UntaxedKinds {
            exempt: of_line_5 + f.exact(&L2_2).0,
            not_object: f.exact(&L5).0 - of_line_5,
            other_period: false,
        })
    })
}

/// The untaxed volumes by kind the liabilities of п. 199.1 ПКУ of a purchase dated `on` are
/// divided by: of the period its share comes from ([`Share::periods`] — the previous year, or the
/// first month with untaxed supplies, п. 199.2, 199.3). An entered share has no volumes by kind:
/// then the untaxed supplies of the previous year the base has, else those of the current year
/// through the month of the purchase ([`UntaxedKinds::other_period`], unverified).
pub fn untaxed_kinds(ctx: &dyn PostingReads, org: &Id, on: Date) -> Result<UntaxedKinds> {
    let _memo = CallMemo::enter(ctx);
    let Some(share) = taxable_share(ctx, org, on)? else {
        return Ok(UntaxedKinds::default());
    };
    let kinds = UntaxedKinds::of_periods(ctx, org, &share.periods)?;
    if share.source != ShareSource::Entered {
        return Ok(kinds);
    }
    let kinds = if kinds.total().is_zero() {
        let month = Period::of(on);
        let year: Vec<Period> = month.year_start().through(month).collect();
        UntaxedKinds::of_periods(ctx, org, &year)?
    } else {
        kinds
    };
    Ok(UntaxedKinds {
        other_period: true,
        ..kinds
    })
}

/// The twelve months of a calendar year.
pub fn year_periods(year: Year) -> Vec<Period> {
    year.first_period().through(year.last_period()).collect()
}

/// Where the share of ст. 199 ПКУ of a purchase comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareSource {
    /// The supplies of the previous calendar year in the database (п. 199.2 ПКУ).
    PreviousYear,
    /// The share of the previous year entered by the accountant (wizard or the VAT section of
    /// the accounting policy): the base has no supplies of that year (п. 199.2 ПКУ).
    Entered,
    /// The first period of the current year with untaxed supplies (п. 199.3 ПКУ).
    FirstUntaxedPeriod,
    /// No such period yet: the month of the purchase (unverified).
    PurchaseMonth,
}

/// The share of the taxable supplies of ст. 199 ПКУ for a purchase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Share {
    /// Percent, 2 decimals (п. 199.2 ПКУ; column 6 of table 1 of Д5).
    pub percent: VatCreditCoef,
    pub source: ShareSource,
    /// The months the share is of (the previous year for an entered one).
    pub periods: Vec<Period>,
    /// What the accountant is told about how the share is computed, with the codes of the
    /// catalogue: the previous year is incomplete in the database, the entered share differs from
    /// the database (the database wins), or the volumes include exempt supplies of benefits to
    /// which ст. 199 ПКУ does not apply.
    pub notes: Vec<(crate::rules::VatNotice, String)>,
}

/// The share of the untaxed supplies, `100 % − share` (ст. 199 ПКУ: the compensating liabilities
/// are VAT × (100 − share) / 100).
pub fn untaxed_part(share: VatCreditCoef) -> Percent {
    Percent::new(Percent::HUNDRED.value() - share.value())
}

/// The percent as the accountant reads it: «30», «52,94».
fn ua_percent(p: impl Into<Percent>) -> String {
    p.into().value().normalize().to_string().replace('.', ",")
}

/// The share of the taxable supplies of ст. 199 ПКУ in percent with 2 decimals for a purchase dated
/// `on`; `None` when there are no supplies to compute it from:
///
/// * if the database covers the whole previous calendar year (accounting in the program started on
///   1 January of that year or earlier) and has supplies of it with untaxed ones, those supplies
///   give the share (п. 199.2 ПКУ);
/// * if the database does not cover the whole previous year (accounting started later than its 1
///   January, [`accounting_start`]) or has no supplies of it, and the share of that year is entered
///   (policy `vat.previousYearShare` for the year `vat.previousYearShareYear` in force on `on`; the
///   wizard «Нове підприємство» writes it), the entered share is used (п. 199.2 ПКУ: a payer that
///   starts in the program keeps the previous year's data elsewhere). An entered 100 % means there
///   were no untaxed supplies, which is п. 199.3, below;
/// * otherwise (no untaxed supplies then, or a new payer without supplies), the actual volumes of
///   the first reporting period (month) of the current year in which untaxed supplies are declared
///   give the share, and it applies to the end of the year (п. 199.3 ПКУ);
/// * if there is no such month yet up to the month of the purchase, the month of the purchase is
///   used (unverified: п. 199.3 does not say what applies before the first such period).
///
/// When the database covers the whole previous year and an entered share differs from its supplies,
/// the database is used and [`Share::notes`] say so. When the database covers only part of the year
/// and nothing is entered, the share is computed from that part, and the warning says that the year
/// is incomplete and asks to enter the share (п. 199.2 ПКУ takes the figures «за попередній
/// календарний рік», not a part of it).
///
/// Computed once per year and month of `on` and entered share in a pass of the call's memo
/// (`engine::posting::memo`), because the warnings of one incoming tax invoice walk every purchase
/// of ст. 199 ПКУ (566 in `demo_it_diia`), and each of them reads the same share.
pub fn taxable_share(ctx: &dyn PostingReads, org: &Id, on: Date) -> Result<Option<Share>> {
    let _memo = CallMemo::enter(ctx);
    let entered = crate::model::policy::VatPolicy::load(ctx, org, on)?.entered_share();
    taxable_share_entered(ctx, org, on, entered)
}

/// Like [`taxable_share`], but takes the entered share of the previous year from `entered`
/// (`(year, percent)` of a policy, possibly one not written yet) instead of the policy in force on
/// `on`.
pub fn taxable_share_entered(
    ctx: &dyn PostingReads,
    org: &Id,
    on: Date,
    entered: Option<(i32, VatCreditCoef)>,
) -> Result<Option<Share>> {
    let _memo = CallMemo::enter(ctx);
    // The share depends on `on` only through its month: the year of п. 199.2 and the months of
    // п. 199.3 up to it.
    remember(ctx, ShareKey(*org, Period::of(on), entered), || {
        share_of(ctx, org, on, entered)
    })
}

/// The key of [`taxable_share_entered`] in the memo of the call: the organization, the month of
/// the purchase and the entered share of the previous year.
#[derive(Hash, PartialEq, Eq)]
struct ShareKey(Id, Period, Option<(i32, VatCreditCoef)>);

/// The call-memo key of [`accounting_start`].
#[derive(Hash, PartialEq, Eq)]
#[repr(transparent)]
struct StartKey(Id);

/// [`taxable_share_entered`] computed.
fn share_of(
    ctx: &dyn PostingReads,
    org: &Id,
    on: Date,
    entered: Option<(i32, VatCreditCoef)>,
) -> Result<Option<Share>> {
    let january = Period::of(on).year_start();
    let previous = january.prev().year_of();
    let (taxed, untaxed) = volumes(ctx, org, &year_periods(previous))?;
    let entered = entered
        .filter(|(y, _)| *y == previous.get())
        .map(|(_, p)| p);
    // The database covers the previous year only from the start of accounting in the program.
    let incomplete_from = remember(ctx, StartKey(*org), || accounting_start(ctx, org))?
        .filter(|s| *s > previous.first_day());
    let mut notes = Vec::new();
    if incomplete_from.is_some()
        && let Some(e) = entered
    {
        // п. 199.2: the share of the whole year, kept outside the program, wins over a part
        if e < VatCreditCoef::HUNDRED {
            return Ok(Some(Share {
                percent: e,
                source: ShareSource::Entered,
                periods: year_periods(previous),
                notes: Vec::new(),
            }));
        }
        // An entered 100 % means there were no untaxed supplies then, so п. 199.3 below applies.
    } else if let Some(base) = VatCreditCoef::of_supplies(taxed, untaxed) {
        if let Some(start) = incomplete_from {
            notes.push((crate::rules::VatNotice::ShareYearIncomplete, format!(
                "Дані за {} рік у базі неповні: облік у програмі ведеться з {}. Частку оподатковуваних операцій ({} %) пораховано з неповних даних, а п. 199.2 ПКУ бере показники за весь рік — введіть частку за {} рік в обліковій політиці (розділ «ПДВ»)",
                previous,
                crate::model::rates::ua_date(start),
                ua_percent(base),
                previous
            )));
        } else if let Some(e) = entered.filter(|e| *e != base) {
            notes.push((crate::rules::VatNotice::ShareEnteredIgnored, format!(
                "Частку оподатковуваних операцій за {} рік введено вручну ({} %), але за цей рік є постачання в базі — використано дані бази ({} %)",
                previous,
                ua_percent(e),
                ua_percent(base)
            )));
        }
        if untaxed.is_positive() {
            return with_excluded_note(
                ctx,
                org,
                &year_periods(previous),
                Share {
                    percent: base,
                    source: ShareSource::PreviousYear,
                    periods: year_periods(previous),
                    notes,
                },
            )
            .map(Some);
        }
    } else if let Some(e) = entered.filter(|e| *e < VatCreditCoef::HUNDRED) {
        return Ok(Some(Share {
            percent: e,
            source: ShareSource::Entered,
            periods: year_periods(previous),
            notes: Vec::new(),
        }));
    }
    // п. 199.3: the first period of the current year with untaxed supplies declared
    let purchase = Period::of(on);
    let mut p = january;
    while p <= purchase {
        let (t, u) = volumes(ctx, org, &[p])?;
        if u.is_positive() {
            return VatCreditCoef::of_supplies(t, u)
                .map(|percent| {
                    with_excluded_note(
                        ctx,
                        org,
                        &[p],
                        Share {
                            percent,
                            source: ShareSource::FirstUntaxedPeriod,
                            periods: vec![p],
                            notes,
                        },
                    )
                })
                .transpose();
        }
        p = p.add_months(1);
    }
    let (t, u) = volumes(ctx, org, &[purchase])?;
    VatCreditCoef::of_supplies(t, u)
        .map(|percent| {
            with_excluded_note(
                ctx,
                org,
                &[purchase],
                Share {
                    percent,
                    source: ShareSource::PurchaseMonth,
                    periods: vec![purchase],
                    notes,
                },
            )
        })
        .transpose()
}

/// Тимчасово (an open question): the volumes of `periods` include exempt supplies of a benefit for
/// whose operations the law does not apply ст. 199 ПКУ (п. 199.6; п. 26, пп. 4 і 5 п. 32, п. 46,
/// п. 99 підрозд. 2 розд. XX: the list `vat_benefit_exclusions`). The share stays as the form of Д5
/// computes it (column 4 of table 1, the whole line 5, ЗІР 101.24 № 44079, 44127, 42450). The
/// accountant is told this, and also that a purchase used only in the taxable supplies and in such
/// supplies gives no liabilities of п. 199.1 (ЗІР № 44079): such a purchase is not «Частково…».
fn with_excluded_note(
    ctx: &dyn PostingReads,
    org: &Id,
    periods: &[Period],
    mut share: Share,
) -> Result<Share> {
    let mut excluded = Amount::ZERO;
    let mut codes: Vec<String> = Vec::new();
    for p in periods {
        for (code, no_share) in excluded_of(ctx, org, *p)? {
            excluded += no_share;
            if !codes.contains(&code) {
                codes.push(code);
            }
        }
    }
    if !excluded.is_positive() {
        return Ok(share);
    }
    let note = format!(
        "У неоподатковувані обсяги частки входять звільнені постачання на {} за пільгами, до яких ст. 199 ПКУ не застосовується (коди {}). Частку пораховано за бланком Д5 — увесь рядок 5 декларації, як рахує ДПС (ЗІР 101.24 № 44079, 44127); чи так має бути, — тимчасове рішення, правило уточнюється. Придбання, яке використовується лише в оподатковуваних операціях і в таких постачаннях, ПЗ за п. 199.1 ПКУ не дає — не позначайте його «Частково в оподатковуваних операціях»",
        crate::model::rates::money(excluded),
        codes.join(", ")
    );
    share
        .notes
        .push((crate::rules::VatNotice::ShareExcludedBenefits, note));
    Ok(share)
}

/// The key of [`excluded_of`] in the memo of the call: the organization and the month.
#[derive(Hash, PartialEq, Eq)]
struct ExcludedKey(Id, Period);

/// The exempt supplies of month `p` that their benefit excludes from ст. 199 ПКУ, as
/// `(code of the benefit, amount)`. Computed once per pass of the call's memo.
fn excluded_of(ctx: &dyn PostingReads, org: &Id, p: Period) -> Result<Vec<(String, Amount)>> {
    remember(ctx, ExcludedKey(*org, p), || {
        let mut out = Vec::new();
        // The list on the date of each supply and under its contract.
        for (code, e) in crate::vat_return::regforms::j0200126::exempt_supplies_by_code(
            // A compensating tax invoice belongs to a calendar month by its date (п. 198.5, 199.1,
            // 201.10 ПКУ), whatever the reporting period of the payer.
            ctx,
            org,
            p.first_day(),
            p.last_day(),
        )? {
            if e.no_share.is_positive() {
                out.push((code, e.no_share));
            }
        }
        Ok(out)
    })
}

/// The first day of accounting in the program (the core's rule, shared with `mod-closing`). `None`
/// means it is not known, and the database is taken as complete.
pub use engine::closing::accounting_start;

/// The compensating liabilities of a VAT amount: the whole VAT for [`CreditUsage::NotObject`]
/// (пп. «а» п. 198.5 ПКУ), VAT × (100 − share) / 100 for [`CreditUsage::Mixed`] (ст. 199 ПКУ;
/// rounded to kopecks by the general rule, `Rounding::Kopeck`), and none if the share is not known.
pub fn liability_of(
    vat: Amount,
    usage: Option<CreditUsage>,
    share: Option<VatCreditCoef>,
) -> Amount {
    match usage {
        Some(CreditUsage::NotObject | CreditUsage::Exempt) => vat,
        // saturate: a mixed use whose share of п. 199.1 is not known yet gives no liability (the
        // doc above: an unknown share gives none)
        Some(CreditUsage::Mixed) => share.map_or(Amount::ZERO, |s| {
            vat.percent(untaxed_part(s), Rounding::Kopeck)
        }),
        // A blank use means only in taxable supplies, so the whole credit stays.
        None => Amount::ZERO,
    }
}

/// The use of the purchase of a tax-credit document ([`USAGE_FIELD`]): `None` if blank (only in
/// taxable supplies); a value that is not a use is the error of the field.
pub fn usage_of(doc: &Document) -> Result<Option<CreditUsage>> {
    doc.header.read(IncomingTaxInvoiceHeader::F.credit_usage)
}

/// The goods `org` bought through `through` whose input VAT the liabilities of п. 198.5 ПКУ
/// compensated at the purchase (`engine::ports::PurchaseTaxInvoices::compensated_goods`). These are
/// the rows with an item of the posted incoming tax invoices marked [`CreditUsage::Exempt`] or
/// [`CreditUsage::NotObject`]: their liabilities are the whole VAT of the invoice on its date
/// (пп. «а», «б» п. 198.5; a row at a rate without VAT had no credit either). Returns
/// `(date of the invoice, quantity)` per item, in the order of the date. A [`CreditUsage::Mixed`]
/// purchase compensates only the untaxed share (ст. 199) and is not included. `items` restricts the
/// result to these goods (the document of a use: the invoices are found by the key of their rows
/// `rows.item`); `None` means every item (the annex Д4 of a period). The invoices are read by the
/// keys of the use (`creditUsage`) either way.
pub fn compensated_goods(
    ctx: &dyn PostingReads,
    org: &Id,
    through: Date,
    items: Option<&[Id]>,
) -> Result<BTreeMap<Id, Vec<(Date, Qty)>>> {
    let mut out: BTreeMap<Id, Vec<(Date, Qty)>> = BTreeMap::new();
    if items.is_some_and(<[Id]>::is_empty) {
        return Ok(out);
    }
    let mut where_ = vec![
        IncomingTaxInvoiceHeader::K
            .credit_usage
            .one_of([&CreditUsage::Exempt, &CreditUsage::NotObject]),
    ];
    if let Some(items) = items {
        where_.push(
            crate::invoices::documents::rows::InvoiceRow::K
                .item
                .is_one_of(items.iter().copied())
                .in_table(crate::invoices::documents::rows::ROWS),
        );
    }
    for doc in ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![crate::invoices::documents::INCOMING.into()]),
        to: Some(through),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        where_,
        ..Default::default()
    })? {
        if !matches!(
            usage_of(&doc)?,
            Some(CreditUsage::Exempt | CreditUsage::NotObject)
        ) || crate::invoices::documents::incoming_tax_invoice::awaits(&doc)?
        {
            continue;
        }
        for row in doc.rows(crate::invoices::documents::rows::ROWS) {
            let Some(item) = row
                .read(crate::invoices::documents::rows::InvoiceRow::F.item)?
                .map(|r| r.id())
            else {
                continue;
            };
            if items.is_some_and(|i| !i.contains(&item)) {
                continue;
            }
            let qty = Qty::new(crate::invoices::documents::rows::row_qty(row)?.value());
            if qty.is_positive() {
                out.entry(item).or_default().push((doc.date, qty));
            }
        }
    }
    Ok(out)
}

/// The compensating liabilities of a document of the tax credit of a purchase (an incoming tax
/// invoice, a tax invoice of type 14 — [`CREDIT_DOCUMENTS`]) by its [`USAGE_FIELD`]: used in
/// supplies that are not an object of VAT (пп. «а» п. 198.5 ПКУ) or partly in taxable supplies
/// (ст. 199 ПКУ) — Dt 949 (non-current assets: 10x, 11x, 12x, 15x) Ct 641 and the `vat_events`
/// event of the consolidated tax invoice of type 08. `what` names the document in the content of the entry («за ПН №12»).
/// The part of the credit of an incoming tax invoice the first event does not cover on its date
/// is taken back with its compensating liabilities and given on the date of the first event by
/// the calculator `vat.input_credit` ([`add_part_liabilities`]).
pub fn post_liabilities(
    ctx: &PostingCtx<'_>,
    doc: &Document,
    what: &str,
    set: &mut MovementSet,
) -> Result<()> {
    use crate::domain::rows::sums_by_rate;
    use crate::invoices::documents::rows::ROWS;
    add_part_liabilities(
        ctx.reads(),
        doc,
        &sums_by_rate(doc.rows(ROWS))?,
        what,
        (ctx.at(), None),
        set,
    )
}

/// The compensating liabilities of a part of the credit of `doc` (`sums` by rate, signed: a part
/// taken back is negative — a red storno of Dt 949 Ct 641 and an expense of `vat_events`), at `at`
/// — the bound the assets of the purchase are read at and `(moment, line)` of a part written by the
/// calculator `vat.input_credit`, `None` for the document's own posting. ПКУ п. 198.5: the
/// liabilities are determined by the goods and services «придбаних для використання в
/// неоподатковуваних операціях - на дату їх придбання»; п. 199.1: «частки сплаченого (нарахованого)
/// податку під час їх придбання»): the compensating liabilities follow the parts of the credit
/// recognized on the dates of the first event — of the invoice of 50 000,00 + 10 000,00 whose first
/// event is 30 000,00 + 6 000,00 at the share of 12 %, 6 000 × 88 % = 5 280,00 on its date and 4
/// 000 × 88 % = 3 520,00 on the date of the first event that covers the rest, not 8 800,00 at once.
/// The share is the one of the document date.
pub fn add_part_liabilities(
    ctx: &dyn PostingReads,
    doc: &Document,
    sums: &std::collections::BTreeMap<String, crate::domain::rows::RateSums>,
    what: &str,
    (before, at): (MomentBound, Option<(Moment, i64)>),
    set: &mut MovementSet,
) -> Result<()> {
    let Some(usage) = usage_of(doc)? else {
        return Ok(());
    };
    let share = if usage == CreditUsage::Mixed {
        let share = taxable_share(ctx, &doc.org, doc.date)?;
        if share.is_none() {
            return Err(Error::field(
                USAGE_FIELD,
                "Частку оподатковуваних операцій за ст. 199 ПКУ не визначити: немає постачань ні за попередній календарний рік, ні за місяць документа. Якщо облік у програмі почато без даних попереднього року, введіть частку в обліковій політиці (розділ «ПДВ»)",
            ));
        }
        share.map(|s| s.percent)
    } else {
        None
    };
    let item = ctx.catalog_by_code(ExpenseItem::CODE, EXPENSE_ITEM)?;
    let scheme_kind = engine::vat::balance_kind::tax_invoice_scheme_kind(ctx)?;
    let (event, norm) = match usage {
        CreditUsage::Mixed => (VatEventKind::PartialUse, "ст. 199 ПКУ".to_string()),
        CreditUsage::NotObject => (
            VatEventKind::NotObjectUse,
            "пп. «а» п. 198.5 ПКУ".to_string(),
        ),
        // The event of the consolidated tax invoice of type 09, code 1, as of the goods and the
        // non-current assets used in an exempt supply (`engine::vat::conditional::Use::Exempt`).
        CreditUsage::Exempt => (VatEventKind::ExemptUse, "пп. «б» п. 198.5 ПКУ".to_string()),
    };
    let note = match share {
        Some(s) => format!(
            "{norm}, частка оподатковуваних операцій {}%",
            s.value().normalize()
        ),
        None => norm,
    };
    let tax = engine::vat::liability::vat_tax_id(ctx)?;
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    // An invoice of a month closed or filed before the update that brought the rule keeps its
    // liabilities on 949.
    let in_cost = usage == CreditUsage::Mixed
        && engine::rule_start::acts_on(
            ctx,
            &doc.org,
            &crate::model::changed_rules::ASSET_LIABILITY_IN_COST,
            doc.date,
        )?;
    // The VAT of the invoice at every rate: a part of it is of its assets and other goods alike.
    let whole =
        crate::domain::rows::sums_by_rate(doc.rows(crate::invoices::documents::rows::ROWS))?;
    for (rate, sums) in sums {
        let Some(bp) = VatRate::parse(rate)
            .filter(|r| r.is_taxed())
            .map(|r| rates.bp(r))
        else {
            continue;
        };
        let vat = liability_of(sums.vat, Some(usage), share);
        if vat.is_zero() {
            continue;
        }
        let base = if sums.vat.is_zero() {
            Amount::ZERO
        } else {
            Amount::new(sums.base.decimal() * vat.decimal() / sums.vat.decimal())
        };
        let words = match at {
            None => format!("Податкові зобов'язання ({note}) {what}"),
            Some((m, _)) if vat.is_negative() => format!(
                "Податкові зобов'язання ({note}) {what} — перенесено на дату першої події (п. 198.5 ПКУ), {}",
                crate::model::rates::ua_date(m.date)
            ),
            Some((m, _)) => format!(
                "Податкові зобов'язання ({note}) {what}, перша подія {} (п. 198.5 ПКУ)",
                crate::model::rates::ua_date(m.date)
            ),
        };
        let (capitalized, expense) = if in_cost {
            let whole = match whole.get(rate) {
                Some(s) => s.vat,
                None => sums.vat.abs(),
            };
            capitalized::parts(ctx, doc, (rate, whole), vat, (before, &set.gl))?
        } else {
            (Vec::new(), vat)
        };
        // The event itself books the compensating liabilities on 641; the consolidated tax invoice
        // of type 08 books nothing (`engine::vat::liability`).
        let mut entries = Vec::new();
        if !expense.is_zero() {
            entries.push(
                acc::entry(
                    acc::OTHER_OPERATING_EXPENSE_ITEMS.with(item.as_ref().map(|i| Ref::new(i.id))),
                    acc::TAX_LIABILITIES.with((None, None, scheme_kind)),
                    expense,
                )
                .content(words.clone()),
            );
        }
        for (asset, part, c) in capitalized {
            entries.push(
                GlEntry::between(c.account, acc::TAX_LIABILITIES.account(), part)
                    .dr_subs([asset])
                    .content(format!("{words} — у первісну вартість (НП(С)БО 7 п. 8)")),
            );
            // The calculator writes the part of a later first event without the tax register of the
            // assets: an asset is in use only after its receipt, the first event of it. The
            // exception is an invoice of several assets received on different dates, one of them in
            // use before the last came: every part is split between all of them, so the tax cost of
            // that one lacks its share (a known limitation, `docs/help/09-assets.md`).
            if at.is_none() {
                set.extend(c.movements);
            }
        }
        let record = VatEventRecord {
            counterparty: None,
            contract: None,
            direction: VatDirection::Out,
            event,
            invoice: None,
            amount_with_vat: (base + vat).abs(),
            vat_amount: vat.abs(),
            rate_bp: bp,
        };
        let mut movement = if vat.is_negative() {
            record.expense()
        } else {
            record.receipt()
        }
        .attrs(match share {
            // The share the liabilities were computed by. The warning of `policy.set`
            // ([`share_change_warning`]) compares it with a newly entered share.
            Some(sh) => json!({"vatRate": rate, "docType": doc.doc_type, "base": base.abs(), SHARE_ATTR: sh.value().normalize().to_string()}),
            None => json!({"vatRate": rate, "docType": doc.doc_type, "base": base.abs()}),
        });
        if let Some((m, line)) = at {
            movement = movement.at(m).line(line);
        }
        for entry in entries {
            let entry = engine::vat::liability::direct(entry, tax.as_deref());
            set.entry(match at {
                Some((m, line)) => entry.at(m).line(line),
                None => entry,
            });
        }
        set.movement(movement);
    }
    Ok(())
}

/// The attribute of a `vat_events` movement `PARTIAL_USE`: the share of ст. 199 ПКУ (percent)
/// its compensating liabilities were computed by.
pub const SHARE_ATTR: &str = "sharePercent";

/// The program does not change the documents posted before the share of ст. 199 was written into
/// the policy: the accountant reposts them, and the program warns that there are posted documents
/// computed by another share. This is the warning of `policy.set`. It covers the posted tax-credit
/// documents dated from `valid_from` whose compensating liabilities of ст. 199 (the `vat_events`
/// movements `PARTIAL_USE`) were computed by a share other than the one the new policy gives on
/// their date ([`taxable_share_entered`] with its `vat.previousYearShare`). The share of a movement
/// is its [`SHARE_ATTR`]; a movement posted before the attribute existed counts by the share of the
/// policy in force. Nothing is reposted.
pub fn share_change_warning(
    ctx: &dyn PostingReads,
    org: &Id,
    valid_from: Date,
    policy: &AccountingPolicy,
) -> Result<Option<String>> {
    let entered = crate::model::policy::VatPolicy::from_policy(policy)?.entered_share();
    // A policy saved for another option keeps the share, so there is nothing to compare.
    if crate::model::policy::VatPolicy::load(ctx, org, valid_from)?.entered_share() == entered {
        return Ok(None);
    }
    let movements = ctx.movements(
        &MovementQuery::new(crate::invoices::queries::first_event::EVENTS, *org)
            .filter(DimFilter::new().eq("event", EVENT_PARTIAL))
            .after(MomentBound::start_of_day(valid_from)),
    )?;
    let mut seen = std::collections::BTreeSet::new();
    let mut found: Vec<String> = Vec::new();
    for m in movements.iter().filter(|m| m.sign > 0) {
        if !seen.insert(m.recorder_id) {
            continue;
        }
        let date = m.moment.date;
        // A movement without a recorded share takes the share of its year; a recorded value that is
        // not a share is error 1008.
        let recorded = match m.attrs_as::<engine::vat::attrs::VatEventAttrs>()?.share()? {
            Some(p) => Some(p),
            None => taxable_share(ctx, org, date)?.map(|s| s.percent),
        };
        let new = taxable_share_entered(ctx, org, date, entered)?.map(|s| s.percent);
        let (Some(old), Some(new)) = (recorded, new) else {
            continue;
        };
        if old == new {
            continue;
        }
        let doc = ctx.document(&m.recorder_id)?;
        found.push(format!(
            "№ {} від {} — {} %, за новою часткою {} %",
            doc.number,
            crate::model::rates::ua_date(doc.date),
            ua_percent(old),
            ua_percent(new)
        ));
    }
    if found.is_empty() {
        return Ok(None);
    }
    let more = found.len().saturating_sub(5);
    let mut list = found.into_iter().take(5).collect::<Vec<_>>().join("; ");
    if more > 0 {
        list.push_str(&format!("; і ще {more}"));
    }
    Ok(Some(format!(
        "Є проведені документи, розраховані за іншою часткою оподатковуваних операцій (ст. 199 ПКУ): {list}. Програма їх сама не змінює: щоб податкові зобов'язання за п. 199.1 ПКУ відповідали новій частці, перепроведіть ці документи або врахуйте різницю «Річним перерахунком частки ПДВ» (п. 199.4 ПКУ)"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::testing::amount;

    #[test]
    fn liabilities_by_usage() {
        // оренда 12 000,00 ПДВ, частка оподатковуваних 20 % → 12 000 × 80 % = 9 600,00
        let twenty: VatCreditCoef = "20".parse().unwrap();
        assert_eq!(
            liability_of(amount("12000"), Some(CreditUsage::Mixed), Some(twenty)),
            amount("9600")
        );
        // ноутбук лише для експортного проєкту: весь ПДВ
        assert_eq!(
            liability_of(amount("10000"), Some(CreditUsage::NotObject), None),
            amount("10000")
        );
        assert_eq!(liability_of(amount("10000"), None, None), Amount::ZERO);
    }
}
