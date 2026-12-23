//! The exact values of № 1-підприємництво (річна) from the general ledger, the master data and the
//! personnel records (the port `engine::ports::Staffing`), before the form is rounded. The rules
//! come from the Роз'яснення щодо показників форми (Держстат, 10.07.2025 № 19.1.2-12/33-25), cited
//! by section.
//!
//! The costs are read from the entries of the year in the same way as the elements of operating
//! expenses of form 2 (lines 2500–2520, `crate::queries::compute::expense_elements`, the method
//! «класи 8 і 9»): the debit of the cost accounts 23, 24, 91–94 (and of class 8, with the function
//! account that the core keeps as the origin of the entry) against the resources, without the
//! internal transfers between them and the closing to 79. The resource determines the column of
//! section 3: 13 is depreciation (гр. 8); 65 is social charges (гр. 10, by person, see
//! [`social_by_activity`]); 66, 471, 477 are labour (гр. 9; also 685 when the expense item has a
//! labour element 81х, the fee of a civil contract under the policy «Рахунок ЦПД = 685»); 64 is
//! taxes (ряд. 505 except the ПДФО, the military levy, the VAT, the profit tax and the ЄСВ); the
//! other provisions 47 give no column. Anything else is materials and services (бланк № 202, гр. 6:
//! «матеріальні витрати та витрати на оплату послуг, використані у виробництві»; Роз'яснення від
//! 10.07.2025 № 19.1.2-12/33-25: the materials «витрачених (спожитих)» and the services of third
//! parties, the financial services except the interest), except the per diem (ряд. 491 / 443) and
//! the sub-accounts 942–948 (see `OUTSIDE`).

use engine::acc;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::NaiveDate;
use engine::core_catalogs::OrganizationData;
use engine::kinds::{ExpenseItem, Organization};
use engine::notice::Notice;
use engine::ports::{EmployerContribution, Staffing, WorkerKind};
use engine::prelude::*;
use engine::typed::Kind;
use engine::year_frame::{OpeningSide, is_opening_entry, opening_side};
use kernel::Exact;

use super::attrs::{Attrs, StatKind, asset_rows};
use super::edition::{SurveyEdition, form};
use crate::queries::compute::ELEMENT_INTERNAL;
use crate::rules::notices::survey::SurveyNotice;

/// The cost accounts whose debits make up the costs (classes 2 and 9; class 8 is [`CLASS8`]).
const COST: &[&str] = &["23", "24", "91", "92", "93", "94"];
/// Class 8 «Витрати за елементами» (80–84).
const CLASS8: &[&str] = &["80", "81", "82", "83", "84"];
/// Sub-accounts of 94 that count neither as material costs nor as services in гр. 6 (бланк № 202,
/// наказ Держстату від 13.08.2026 № 202). The Роз'яснення від 10.07.2025 № 19.1.2-12/33-25 count in
/// this column the materials consumed and the services paid to third parties (including financial
/// services other than interest) and exclude («не включає») the goods for resale (943, МР № 433
/// п. 3.37), losses from spoilage, fines and penalties. The negative difference of a currency
/// purchase (942), exchange differences, bad debts and write-downs are neither a consumed material
/// nor a paid service. The Роз'яснення were written for an earlier form, and none is published for
/// № 202. The services «performed by third parties» exclude financial assets (Регламент (ЄС)
/// 2020/1197, змінна 240101, read in a secondary copy **(unverified)**). The bank fee of a currency
/// purchase is a financial service of гр. 6: it is posted to 92, not to 942.
const OUTSIDE: &[&str] = &["942", "943", "944", "945", "946", "947", "948"];
/// The revenue (розд. IV.3): 701–703 and the income from the operating lease 713, less the
/// deductions 704 net of their own reversals. The VAT of a return (Дт 643 Кт 704) is not a
/// deduction from the revenue without VAT.
const REVENUE: &[&str] = &["701", "702", "703", "713"];
/// The deductions from the revenue (704).
const DEDUCTIONS: &str = acc::REVENUE_DEDUCTIONS.code();
/// Operating lease income, included in the revenue of the form alongside line 2000 of form 2
/// (Роз'яснення, розд. XIII: «ряд. 300 гр. 2 … рахунок 70 або 70 і 71»).
const LEASE_INCOME: &str = acc::OPERATING_LEASE_INCOME.code();
/// The credits of a capital investment made by the enterprise itself (гр. 3, 4, розд. IV.4–5).
const OWN_PRODUCTION: &[&str] = &[
    "13", "20", "22", "23", "25", "26", "471", "65", "66", "91", "92",
];
/// The taxes of 64 that are not «податки та збори, пов'язані з виробництвом» (ряд. 505, розд. VI.6:
/// «не відображає податку на прибуток підприємств, єдиного внеску …, сум ПДВ», nor the taxes
/// withheld from the employees). These are codes of the core catalog `tax`.
const NOT_PRODUCTION_TAXES: &[&str] = &["pdfo", "military_levy", "vat", "profit_tax", "esv"];
/// The divisions of ОНП of the energy products (ряд. 504, розд. VI.5): coal, oil and gas, coke
/// and oil products, electricity, gas, steam.
const ENERGY: &[&str] = &["05", "06", "19", "35"];
/// The КВЕД classes for the lease of own assets (ряд. 106).
const LEASE_OUT: &[&str] = &["68.20", "77.11", "77.12", "77.3"];
/// The classes of construction (ряд. 501, розд. VI.2): section F.
const CONSTRUCTION: &[&str] = &["41", "42", "43"];

fn starts_any(account: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|p| account.starts_with(p))
}

/// The values the accountant enters (the events and the counts the ledger does not have).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Inputs {
    /// Ряд. 100: the months of activity in the year (1–12).
    pub activity_months: i64,
    /// Ряд. 101–104: the event of the year and its date.
    pub event: Option<(String, NaiveDate)>,
    /// Ряд. 602: the unpaid owners and members of their families.
    pub unpaid_owners: i64,
    /// Ряд. 507, 508: the shops and their trading area, m².
    pub shops: i64,
    pub shop_area: i64,
    /// «Інформація щодо відсутності даних»: `TERMINATED` або `REORGANIZED`.
    pub no_data: String,
    /// Ряд. 503: study leaves, severance pay and the additional pay for temporary disability, UAH
    /// (the kinds of accruals are not in the ledger).
    pub line503: Amount,
}

/// The section 3 values of one КВЕД class (UAH).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Activity {
    pub name: String,
    /// Гр. 2.
    pub revenue: Amount,
    /// Гр. 3, 4.
    pub own_use: Amount,
    pub own_invest: Amount,
    /// Гр. 5.
    pub capex: Amount,
    /// Гр. 6, 7.
    pub materials: Amount,
    pub subcontract: Amount,
    /// Гр. 8, 9, 10.
    pub depreciation: Amount,
    pub labor: Amount,
    pub social: Amount,
    /// Гр. 9 by the employee that the entry names (in the subconto), used to split гр. 10 by
    /// person. Not a column of the form.
    pub labor_by_person: BTreeMap<String, Amount>,
    /// The share of the workers' person-days (гр. 1), by kind.
    pub worker_days: BTreeMap<WorkerKind, Exact>,
    /// The cost of the products, goods, works and services sold (Дт 90). Together with гр. 3 and 4
    /// it is the allocation base by which the workers shared by several activities are spread
    /// (Роз'яснення, розд. IV.2: «пропорційно витратам»). Not a column of the form.
    pub cost_of_sales: Amount,
}

/// One row of section 8 (UAH).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AssetMoves {
    pub start: Amount,
    pub revaluation: Amount,
    pub received: Amount,
    pub received_new: Amount,
    pub disposed: Amount,
    pub sold: Amount,
    pub liquidated: Amount,
    pub end: Amount,
    pub wear_start: Amount,
    pub wear_end: Amount,
    pub depreciation: Amount,
}

/// One row of section 9.1 (UAH): гр. 2 нові, 3 були у використанні, 4 поліпшення, 6 фінансовий
/// лізинг (гр. 5 «капітальний ремонт» is not distinguished from the improvements).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CapexMoves {
    pub new: Amount,
    pub used: Amount,
    pub improvement: Amount,
    pub lease: Amount,
    /// Section 9.2: the VAT of the investment documents, that is, its tax credit.
    pub vat: Amount,
}

impl CapexMoves {
    pub fn total(&self) -> Amount {
        self.new + self.used + self.improvement
    }
}

/// The workers of the year (гр. 1, ряд. 600, 601).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Workers {
    /// The annual average of each kind (Σ of the 12 monthly averages, each a whole number, / 12,
    /// rounded by the even digit).
    pub average: BTreeMap<WorkerKind, i64>,
    /// The full-time equivalent of each kind, the same way.
    pub fte: BTreeMap<WorkerKind, i64>,
    /// The hours worked (unrounded).
    pub hours: Exact,
    /// Whether the port of the personnel records is installed.
    pub available: bool,
}

/// Section 2 of the form: the organization sold goods or services abroad.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Abroad {
    pub trade: bool,
    pub services: bool,
}

/// Section 1 of the form, rows 105 and 106: it rented assets in, leased assets out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Leases {
    pub leased_in: bool,
    pub leased_out: bool,
}

/// The exact values of the form for a year.
#[derive(Debug, Clone)]
pub struct Survey {
    pub year: kernel::Year,
    pub edition: SurveyEdition,
    pub deadline: NaiveDate,
    pub title: String,
    pub number: String,
    pub inputs: Inputs,
    /// The main class of КВЕД of the organization (code, name).
    pub main_kved: (String, String),
    /// Section 3 by the class of КВЕД (the main class first in the presentation).
    pub activities: BTreeMap<String, Activity>,
    pub workers: Workers,
    /// Гр. 11–16 (start, end) and 17.
    pub wip: (Amount, Amount),
    pub finished: (Amount, Amount),
    pub goods: (Amount, Amount),
    pub goods_bought: Amount,
    /// Section 4: the material costs by the row, the costs without an ОНП code by expense item.
    pub products: BTreeMap<String, Amount>,
    pub unclassified: BTreeMap<String, Amount>,
    pub lease: Amount,
    pub agency: Amount,
    pub per_diem: Amount,
    /// Section 5.
    pub asset_sale: Amount,
    pub construction: Amount,
    pub subsidies: Amount,
    pub energy: Amount,
    pub taxes: Amount,
    /// Section 2.
    pub abroad: Abroad,
    /// Section 1, rows 105, 106.
    pub leases: Leases,
    /// Section 7.
    pub materials_stock: (Amount, Amount),
    /// Section 8 by the row 1110…1300, 1400 (the capital investments in progress) and 1500.
    pub assets: BTreeMap<String, AssetMoves>,
    /// Section 9.1 by the row (2110…2300 and their details 2141…2324).
    pub capex_rows: BTreeMap<String, CapexMoves>,
    /// The elements of form 2 (2500 + 2520) for the reconciliation with гр. 6.
    pub elements_material_other: Amount,
    /// Line 2000 of form 2 and the income from the operating lease (713) of the year, for the
    /// reconciliation with гр. 2.
    pub net_revenue: Amount,
    pub lease_income: Amount,
    /// Remarks on the figures ([`SurveyNotice::Remark`]).
    pub notices: Vec<Notice>,
}

/// Computes the form for `year`.
pub fn compute(ctx: &ReadCtx<'_>, org: &Id, year: i32, inputs: Inputs) -> Result<Survey> {
    let f = form();
    let edition = f.edition_for(year)?.clone();
    let the_year = kernel::Year::new(year).map_err(|_| Error::field("year", "Рік"))?;
    let (from, to) = (the_year.first_day(), the_year.last_day());
    let card = ctx
        .catalog_item_of(Organization::CODE, org)?
        .data_draft::<OrganizationData>()
        .strict()?;
    let main_kved = (
        // saturate: without a main КВЕД on the card, the activity has no code (the survey asks to
        // fill it in)
        card.kved.unwrap_or_default(),
        // saturate: without a name of the main КВЕД on the card, the name is empty
        card.kved_name.unwrap_or_default(),
    );
    let mut s = Survey {
        year: the_year,
        deadline: f.deadline(ctx, &engine::calendar::NormCalendar::load(ctx)?, the_year)?,
        title: f.title.clone(),
        number: f.number.clone(),
        edition,
        inputs,
        main_kved: main_kved.clone(),
        activities: BTreeMap::new(),
        workers: Workers::default(),
        wip: Default::default(),
        finished: Default::default(),
        goods: Default::default(),
        goods_bought: Amount::ZERO,
        products: BTreeMap::new(),
        unclassified: BTreeMap::new(),
        lease: Amount::ZERO,
        agency: Amount::ZERO,
        per_diem: Amount::ZERO,
        asset_sale: Amount::ZERO,
        construction: Amount::ZERO,
        subsidies: Amount::ZERO,
        energy: Amount::ZERO,
        taxes: Amount::ZERO,
        abroad: Abroad::default(),
        leases: Leases::default(),
        materials_stock: Default::default(),
        assets: BTreeMap::new(),
        capex_rows: BTreeMap::new(),
        elements_material_other: Amount::ZERO,
        net_revenue: Amount::ZERO,
        lease_income: Amount::ZERO,
        notices: Vec::new(),
    };
    if main_kved.0.is_empty() {
        s.notices.push(Notice::new(
            SurveyNotice::Remark,
            "У картці організації не вказано основний вид діяльності (КВЕД): показники без ознаки КВЕД не розподілено за видами діяльності",
        ));
    }
    let mut a = Attrs::default();
    let entries = ctx.gl_entries(&EntryQuery {
        org: Some(*org),
        from: Some(from),
        to: Some(to),
        ..Default::default()
    })?;
    let before = from
        .pred_opt()
        .ok_or_else(|| Error::internal(format!("немає дня перед {from}")))?;
    let mut start_cards = asset_balances(ctx, org, before)?;
    // The balances entered in the year (the first year in the program): the opening entries against
    // 00 are the balances at the start of the year.
    for e in &entries {
        let g = &e.entry;
        if opening_side(g) == Some(OpeningSide::Debit)
            && starts_any(&g.dr, &["10", "11", "12"])
            && let Some(c) = &g.dr_sub[0]
        {
            *start_cards.entry(c.clone()).or_default() += g.amount;
        }
    }
    let social = ledger(ctx, &mut s, &mut a, &entries, &start_cards)?;
    let contributions = match ctx.port::<dyn Staffing>() {
        Some(p) => p.employer_contributions(ctx, org, from, to)?,
        None => Vec::new(),
    };
    social_by_activity(ctx, &mut s, &mut a, &social, &contributions)?;
    balances(ctx, org, from, to, &entries, &mut s, &mut a)?;
    super::workers::workers(ctx, org, year, &mut s, &mut a)?;
    s.net_revenue = crate::queries::totals::net_revenue(ctx, org, from, to)?.amount();
    let policy = crate::model::policy::StatementsPolicy::of(&ctx.policy(org, to)?)?;
    for (e, _, v) in crate::queries::compute::expense_elements(ctx, org, from, to, &policy)? {
        if matches!(
            e,
            crate::model::edition::Element::Materials | crate::model::edition::Element::Other
        ) {
            s.elements_material_other += v;
        }
    }
    Ok(s)
}

impl Survey {
    pub(super) fn activity(&mut self, kved: Option<(String, String)>) -> &mut Activity {
        // saturate: an entry without its КВЕД goes to the main activity of the organization
        let (code, name) = kved.unwrap_or_else(|| self.main_kved.clone());
        let a = self.activities.entry(code).or_default();
        if a.name.is_empty() {
            a.name = name;
        }
        a
    }
}

/// Reads the entries of the year: revenue, costs, capital investments and the events of sections 1,
/// 2, 5. Returns the ЄСВ of the costs (гр. 10) by the document that charged it; it is spread over
/// the classes by person afterwards ([`social_by_activity`]).
fn ledger(
    ctx: &ReadCtx<'_>,
    s: &mut Survey,
    a: &mut Attrs,
    entries: &[StoredGlEntry],
    start_cards: &BTreeMap<String, Amount>,
) -> Result<BTreeMap<Id, Amount>> {
    let mut social: BTreeMap<Id, Amount> = BTreeMap::new();
    // The documents of the capital investments: their investments by row and their purchases.
    let mut capex_docs: HashMap<Id, Vec<(String, Amount)>> = HashMap::new();
    let mut purchases: HashMap<Id, Amount> = HashMap::new();
    let mut vat: HashMap<Id, Amount> = HashMap::new();
    for e in entries {
        let g = &e.entry;
        if g.dr.is_empty() || g.cr.is_empty() || is_opening_entry(g) {
            continue;
        }
        if g.dr.starts_with(engine::acc::FINANCIAL_RESULTS.code())
            || g.cr.starts_with(engine::acc::FINANCIAL_RESULTS.code())
        {
            continue;
        }
        revenue(ctx, s, a, g)?;
        cost_of_sales(ctx, s, a, g)?;
        if (starts_any(&g.dr, COST) || starts_any(&g.dr, CLASS8))
            && let Some(esv) = cost(ctx, s, a, g)?
        {
            *social.entry(e.recorder_id).or_default() += esv;
        }
        // Energy bought to stock (ряд. 504: «придбання», not the use).
        if starts_any(&g.dr, &["20", "22"]) && starts_any(&g.cr, &["63", "68", "37"]) {
            let onp = a.onp_of(ctx, &[&g.dr_sub[0]])?;
            if onp.as_deref().is_some_and(|o| starts_any(o, ENERGY)) {
                s.energy += g.amount;
            }
        }
        // Goods bought for resale (гр. 17, розд. IV.15).
        if g.dr.starts_with(engine::acc::GOODS.code())
            && !starts_any(&g.dr, &["285", "286"])
            && starts_any(&g.cr, &["63", "68", "37"])
        {
            s.goods_bought += g.amount;
        }
        // Section 2: goods and services bought from a nonresident. A service is what № 9-ЗЕЗ
        // counts, «послуг, наданих нерезидентом» (Роз'яснення до № 9-ЗЕЗ, розд. II п. 1): an
        // expense of the cost accounts or of future periods. The exchange differences on the debt
        // to a nonresident supplier (Дт 945 Кт 632) and the other sub-accounts 942–948 are not a
        // purchase of a service (a goods-only import is «Ні» in ряд. 201).
        if starts_any(&g.cr, &["63", "68"]) && a.nonresident(ctx, &[&g.cr_sub[0], &g.cr_sub[1]])? {
            if (starts_any(&g.dr, COST)
                || starts_any(&g.dr, CLASS8)
                || g.dr.starts_with(engine::acc::PREPAID_EXPENSES.code()))
                && !starts_any(&g.dr, OUTSIDE)
            {
                s.abroad.services = true;
                s.abroad.trade = true;
            } else if starts_any(&g.dr, &["15", "20", "22", "28"]) {
                s.abroad.trade = true;
            }
        }
        if starts_any(
            &g.cr,
            &[
                engine::acc::SUPPLIERS_GROUP.code(),
                engine::acc::OTHER_DEBTORS_GROUP.code(),
            ],
        ) && !starts_any(
            &g.dr,
            &[engine::acc::TAXES.code(), engine::acc::TAX_CREDIT.code()],
        ) {
            *purchases.entry(e.recorder_id).or_default() += g.amount;
        }
        if starts_any(
            &g.dr,
            &[engine::acc::TAXES.code(), engine::acc::TAX_CREDIT.code()],
        ) && starts_any(
            &g.cr,
            &[
                engine::acc::SUPPLIERS_GROUP.code(),
                engine::acc::OTHER_DEBTORS_GROUP.code(),
                engine::acc::OTHER_SETTLEMENTS.code(),
            ],
        ) {
            *vat.entry(e.recorder_id).or_default() += g.amount;
        }
        if g.dr.starts_with(engine::acc::CAPITAL_INVESTMENTS.code())
            && !g.cr.starts_with(engine::acc::CAPITAL_INVESTMENTS.code())
        {
            capex(ctx, s, a, g, e.recorder_id, start_cards, &mut capex_docs)?;
        }
        // Section 5, ряд. 500: the sale of non-current assets (712, the core item `asset_sale`).
        if g.cr
            .starts_with(engine::acc::OTHER_CURRENT_ASSET_SALES_INCOME.code())
            && a.code_of(ctx, &g.cr_sub[0])? == "asset_sale"
        {
            s.asset_sale += g.amount;
        }
        if g.dr
            .starts_with(engine::acc::OTHER_CURRENT_ASSET_SALES_INCOME.code())
            && a.code_of(ctx, &g.dr_sub[0])? == "asset_sale"
        {
            s.asset_sale -= g.amount;
        }
        // ряд. 502: the targeted financing recognised as income (Дт 48 Кт 71)
        if g.dr.starts_with(engine::acc::TARGET_FINANCING.code())
            && g.cr.starts_with(engine::acc::OTHER_OPERATING_INCOME.code())
        {
            s.subsidies += g.amount;
        }
    }
    // Section 9.2: takes the VAT of a capital investment document in the share that the investment
    // has in its purchases (the tax credit, п. 198.1 ПКУ: the VAT that the documents carry
    // separately).
    for (doc, rows) in capex_docs {
        let (Some(v), Some(total)) = (vat.get(&doc), purchases.get(&doc)) else {
            continue;
        };
        if !total.is_positive() {
            continue;
        }
        for (row, amount) in rows {
            let share = amount.decimal() / total.decimal();
            let part = v.mul_dec(share);
            s.capex_rows.entry(row).or_default().vat += part;
        }
    }
    Ok(social)
}

fn revenue(ctx: &ReadCtx<'_>, s: &mut Survey, a: &mut Attrs, g: &GlEntry) -> Result<()> {
    let (sign, own, other) = if starts_any(&g.cr, REVENUE) || g.cr.starts_with(DEDUCTIONS) {
        (g.amount, &g.cr_sub, &g.dr_sub)
    } else if starts_any(&g.dr, REVENUE) || g.dr.starts_with(DEDUCTIONS) {
        (Amount::ZERO - g.amount, &g.dr_sub, &g.cr_sub)
    } else {
        return Ok(());
    };
    if g.cr.starts_with(LEASE_INCOME) {
        s.lease_income += g.amount;
    } else if g.dr.starts_with(LEASE_INCOME) {
        s.lease_income -= g.amount;
    }
    let kved = a.kved_of(
        ctx,
        &[&other[0], &other[1], &other[2], &own[0], &own[1], &own[2]],
    )?;
    let account = if sign.is_negative() { &g.dr } else { &g.cr };
    if a.nonresident(ctx, &[&other[0], &other[1]])? {
        s.abroad.trade = true;
        if account.starts_with(engine::acc::REVENUE_SERVICES.code())
            || account.starts_with(engine::acc::OPERATING_LEASE_INCOME.code())
        {
            s.abroad.services = true;
        }
    }
    // saturate: an entry without its КВЕД goes to the main activity of the organization
    let code = kved.as_ref().map_or(s.main_kved.0.clone(), |k| k.0.clone());
    if starts_any(&code, CONSTRUCTION) {
        s.construction += sign;
    }
    if starts_any(&code, LEASE_OUT) && sign.is_positive() {
        s.leases.leased_out = true;
    }
    s.activity(kved).revenue += sign;
    Ok(())
}

/// The cost of sales by КВЕД class (Дт 901–903, less the reversals Кт 90 against accounts other
/// than 79): the class of the item, the contract or the expense item of the entry, otherwise the
/// main class. This is the allocation base for the shared workers.
fn cost_of_sales(ctx: &ReadCtx<'_>, s: &mut Survey, a: &mut Attrs, g: &GlEntry) -> Result<()> {
    let sign = if g.dr.starts_with(engine::acc::COST_OF_SALES.code())
        && !g.cr.starts_with(engine::acc::COST_OF_SALES.code())
    {
        g.amount
    } else if g.cr.starts_with(engine::acc::COST_OF_SALES.code())
        && !g.dr.starts_with(engine::acc::COST_OF_SALES.code())
    {
        Amount::ZERO - g.amount
    } else {
        return Ok(());
    };
    let kved = a.kved_of(
        ctx,
        &[
            &g.dr_sub[0],
            &g.dr_sub[1],
            &g.dr_sub[2],
            &g.cr_sub[0],
            &g.cr_sub[1],
            &g.cr_sub[2],
        ],
    )?;
    s.activity(kved).cost_of_sales += sign;
    Ok(())
}

/// Adds one cost entry to its column. The social charges (гр. 10) are returned rather than added,
/// because they are spread by person at the end ([`social_by_activity`]).
fn cost(ctx: &ReadCtx<'_>, s: &mut Survey, a: &mut Attrs, g: &GlEntry) -> Result<Option<Amount>> {
    if starts_any(&g.cr, ELEMENT_INTERNAL) {
        return Ok(None);
    }
    // An expense on class 8 keeps the function account it belongs to (the origin).
    let (own, own_sub) = match (&g.origin, starts_any(&g.dr, CLASS8)) {
        (Some(o), true) => (o.account.as_str(), &o.sub),
        _ => (g.dr.as_str(), &g.dr_sub),
    };
    if starts_any(own, OUTSIDE) || starts_any(&g.dr, OUTSIDE) {
        return Ok(None);
    }
    let subs = [
        &g.cr_sub[0],
        &g.cr_sub[1],
        &g.cr_sub[2],
        &own_sub[0],
        &own_sub[1],
        &own_sub[2],
    ];
    let own_subs = [&own_sub[0], &own_sub[1], &own_sub[2]];
    let amount = g.amount;
    let cr = g.cr.as_str();
    if cr.starts_with(engine::acc::DEPRECIATION.code()) {
        let kved = a.kved_of(ctx, &own_subs)?;
        s.activity(kved).depreciation += amount;
        return Ok(None);
    }
    if cr.starts_with(engine::acc::INSURANCE_SETTLEMENTS.code()) {
        // The ЄСВ has no employee subconto, so it is spread by person at the end.
        return Ok(Some(amount));
    }
    let labour_685 = cr.starts_with(engine::acc::OTHER_CREDITORS.code())
        && a.cost_element_of(ctx, &own_subs)?.starts_with("81");
    if starts_any(cr, &["66", "471", "477"]) || labour_685 {
        let kved = a.kved_of(ctx, &subs)?;
        let person = a.employee_of(ctx, &subs)?;
        let act = s.activity(kved);
        act.labor += amount;
        if let Some(p) = person {
            *act.labor_by_person.entry(p).or_default() += amount;
        }
        return Ok(None);
    }
    if cr.starts_with(engine::acc::TAX_SETTLEMENTS.code()) {
        let tax = a.code_of(ctx, &g.cr_sub[0])?;
        if !NOT_PRODUCTION_TAXES.contains(&tax.as_str()) {
            s.taxes += amount;
        }
        return Ok(None);
    }
    if cr.starts_with(engine::acc::PROVISIONS.code()) {
        return Ok(None);
    }
    let kind = a.kind_of(ctx, &own_subs)?;
    if kind == Some(StatKind::PerDiem) {
        s.per_diem += amount;
        return Ok(None);
    }
    let kved = a.kved_of(ctx, &subs)?;
    let act = s.activity(kved);
    act.materials += amount;
    if kind == Some(StatKind::Subcontract) {
        act.subcontract += amount;
    }
    let onp = a.onp_of(ctx, &subs)?;
    let row = onp
        .as_deref()
        .and_then(|o| s.edition.product_line(o))
        .map(|r| r.line.clone());
    match row {
        Some(line) => {
            if kind == Some(StatKind::LeaseOverYear) && s.edition.lease_of.contains(&line) {
                s.lease += amount;
            }
            if kind == Some(StatKind::RecruitmentAgency) && s.edition.agency_of.contains(&line) {
                s.agency += amount;
            }
            *s.products.entry(line).or_default() += amount;
        }
        None => {
            let label = expense_label(ctx, &own_subs, onp.as_deref())?;
            *s.unclassified.entry(label).or_default() += amount;
        }
    }
    if let Some(o) = onp.as_deref() {
        if starts_any(o, ENERGY) && !starts_any(cr, &["20", "22"]) {
            s.energy += amount;
        }
        if starts_any(o, &["68", "77"]) || kind == Some(StatKind::LeaseOverYear) {
            s.leases.leased_in = true;
        }
    }
    Ok(None)
}

/// The name of the expense item of an entry without a row of section 4, for the notice.
fn expense_label(ctx: &ReadCtx<'_>, subs: &[&Option<String>], onp: Option<&str>) -> Result<String> {
    let mut name = String::new();
    for s in subs.iter().filter_map(|s| s.as_ref()) {
        if let Ok(id) = Id::parse(s)
            && let Some(i) = ctx.catalog_item_opt(&id)?
            && i.catalog_type == ExpenseItem::CODE
        {
            name = i.name;
            break;
        }
    }
    if name.is_empty() {
        name = "без статті витрат".into();
    }
    Ok(match onp {
        Some(o) => format!("{name} (код ОНП {o} не відповідає рядкам бланка)"),
        None => name,
    })
}

fn capex(
    ctx: &ReadCtx<'_>,
    s: &mut Survey,
    a: &mut Attrs,
    g: &GlEntry,
    recorder: Id,
    start_cards: &BTreeMap<String, Amount>,
    docs: &mut HashMap<Id, Vec<(String, Amount)>>,
) -> Result<()> {
    let main = s.main_kved.clone();
    let amount = g.amount;
    // гр. 3, 4: made by the enterprise itself (розд. IV.4, IV.5)
    if starts_any(&g.cr, OWN_PRODUCTION) {
        let act = s.activity(Some(main.clone()));
        act.own_use += amount;
        act.own_invest += amount;
    }
    // The free receipt is no capital investment (розд. X.3).
    if g.cr
        .starts_with(engine::acc::DONATED_NONCURRENT_ASSETS.code())
    {
        return Ok(());
    }
    // гр. 5: the tangible assets 151, 152, 153, 155 (розд. IV.6)
    if starts_any(&g.dr, &["151", "152", "153", "155"]) {
        s.activity(Some(main)).capex += amount;
    }
    let card = a.asset(ctx, &g.dr_sub[0], &g.dr)?;
    let (_, row, detail) = asset_rows(card.kind);
    let improvement = g.dr_sub[0]
        .as_ref()
        .and_then(|c| start_cards.get(c))
        .is_some_and(|v| v.is_positive());
    let lease =
        g.cr.starts_with(engine::acc::FINANCE_LEASE_LIABILITIES.code());
    for r in [row, detail].into_iter().filter(|r| !r.is_empty()) {
        let m = s.capex_rows.entry(r.to_string()).or_default();
        if improvement {
            m.improvement += amount;
        } else if card.used {
            m.used += amount;
        } else {
            m.new += amount;
        }
        if lease {
            m.lease += amount;
        }
    }
    docs.entry(recorder)
        .or_default()
        .push((row.to_string(), amount));
    if !detail.is_empty() {
        docs.entry(recorder)
            .or_default()
            .push((detail.to_string(), amount));
    }
    Ok(())
}

/// The employer's ЄСВ (гр. 10) by КВЕД class, by person. The Роз'яснення Держстату від 10.07.2025
/// № 19.1.2-12/33-25 read гр. 10 by the people of each activity: розд. IV п. 11 says «суму єдиного
/// внеску на загальнообов'язкове державне соціальне страхування всіх працівників підприємства, що
/// сплачується роботодавцем»; розд. I п. 2 says the form is made «з використанням регістрів
/// бухгалтерського обліку»; a proportion is provided only for the workers of several activities
/// (розд. IV п. 2). The entries Дт 23 / 91–94 Кт 651 have no employee, so:
/// 1. the ЄСВ of the costs of a document that the payroll charged by person
///    ([`Staffing::employer_contributions`]) goes to its persons in proportion to their
///    contributions in the document ([`social_by_person`]);
/// 2. a person's contribution goes where their pay (гр. 9) went, in the same proportion; for a
///    person without pay in the year it goes to the class on their card ([`spread_social`]);
/// 3. the rest (a contribution without a person: a manual entry, a closing document) goes in
///    proportion to гр. 9 of the people whose contribution is not known by person, and when there
///    are none, in proportion to the whole гр. 9.
fn social_by_activity(
    ctx: &ReadCtx<'_>,
    s: &mut Survey,
    a: &mut Attrs,
    social: &BTreeMap<Id, Amount>,
    contributions: &[EmployerContribution],
) -> Result<()> {
    if social.values().all(|v| v.is_zero()) {
        return Ok(());
    }
    let mut persons: BTreeMap<Id, BTreeMap<String, Amount>> = BTreeMap::new();
    for c in contributions {
        *persons
            .entry(c.document)
            .or_default()
            .entry(c.employee.to_string())
            .or_default() += c.amount;
    }
    let (by_person, rest) = social_by_person(social, &persons)?;
    let main = s.main_kved.clone();
    s.activity(Some(main.clone()));
    let mut homes = BTreeMap::new();
    for p in by_person.keys() {
        if s.activities
            .values()
            .any(|x| x.labor_by_person.contains_key(p))
        {
            continue;
        }
        let kved = a.kved_of(ctx, &[&Some(p.clone())])?;
        // saturate: a card without a class uses the main class, as [`Survey::activity`] does
        let code = kved.as_ref().map_or(main.0.clone(), |k| k.0.clone());
        s.activity(kved);
        homes.insert(p.clone(), code);
    }
    spread_social(&mut s.activities, &by_person, rest, &homes, &main.0)
}

/// Weights [`Amount::allocate`] can spread by without a share of the wrong sign: not all zero,
/// none of the sign opposite to their sum.
fn same_sign(w: &[Amount]) -> bool {
    let sum = w.iter().fold(Amount::ZERO, |x, y| x + *y);
    !sum.is_zero()
        && w.iter()
            .all(|x| x.is_zero() || x.is_negative() == sum.is_negative())
}

/// `total` in the proportion of the amounts `w` ([`Amount::allocate`]).
fn spread(total: Amount, w: &[Amount]) -> Result<Vec<Amount>> {
    let weights: Vec<_> = w.iter().map(|x| x.decimal()).collect();
    Ok(Amount::allocate(total, &weights)?)
}

/// Splits the ЄСВ of the costs by document (`social`) between the persons that the payroll charged
/// it to in the document (`persons`: document → person → contribution), in proportion to their
/// contributions. The second value is the ЄСВ of the documents without persons (or with
/// contributions of both signs, a reversal mixed with an accrual).
fn social_by_person(
    social: &BTreeMap<Id, Amount>,
    persons: &BTreeMap<Id, BTreeMap<String, Amount>>,
) -> Result<(BTreeMap<String, Amount>, Amount)> {
    let mut out: BTreeMap<String, Amount> = BTreeMap::new();
    let mut rest = Amount::ZERO;
    for (doc, total) in social {
        let Some(ps) = persons.get(doc) else {
            rest += *total;
            continue;
        };
        let w: Vec<Amount> = ps.values().copied().collect();
        if !same_sign(&w) {
            rest += *total;
            continue;
        }
        for (p, v) in ps.keys().zip(spread(*total, &w)?) {
            *out.entry(p.clone()).or_default() += v;
        }
    }
    Ok((out, rest))
}

/// Гр. 10 of every class: each employee's contribution is spread over the classes in proportion to
/// their pay (`homes` gives the class of an employee without pay); the `rest` is spread in
/// proportion to the pay of the employees without a known contribution, otherwise to the whole pay,
/// and otherwise goes to the `main` class.
fn spread_social(
    activities: &mut BTreeMap<String, Activity>,
    by_person: &BTreeMap<String, Amount>,
    rest: Amount,
    homes: &BTreeMap<String, String>,
    main: &str,
) -> Result<()> {
    let keys: Vec<String> = activities.keys().cloned().collect();
    let zeros =
        || -> BTreeMap<String, Amount> { keys.iter().map(|k| (k.clone(), Amount::ZERO)).collect() };
    let (mut social, mut covered) = (zeros(), zeros());
    for (p, v) in by_person {
        let pay: Vec<Amount> = keys
            .iter()
            .map(|k| {
                let paid = activities[k].labor_by_person.get(p);
                // saturate: a class in which the person has no pay gets zero weight
                paid.copied().unwrap_or(Amount::ZERO)
            })
            .collect();
        if same_sign(&pay) {
            for ((k, part), paid) in keys.iter().zip(spread(*v, &pay)?).zip(&pay) {
                *social.entry(k.clone()).or_default() += part;
                *covered.entry(k.clone()).or_default() += *paid;
            }
        } else {
            // saturate: an employee without pay in the year gets the class on their card (`homes`);
            // an employee whose pay has both signs gets the main class (Роз'яснення, розд. I.6,
            // IV.2)
            let home = homes.get(p).map_or(main, String::as_str);
            *social.entry(home.to_string()).or_default() += *v;
        }
    }
    if !rest.is_zero() {
        let free: Vec<Amount> = keys
            .iter()
            .map(|k| activities[k].labor - covered[k])
            .collect();
        let all: Vec<Amount> = keys.iter().map(|k| activities[k].labor).collect();
        match [free, all].into_iter().find(|w| same_sign(w)) {
            Some(w) => {
                for (k, part) in keys.iter().zip(spread(rest, &w)?) {
                    *social.entry(k.clone()).or_default() += part;
                }
            }
            None => *social.entry(main.to_string()).or_default() += rest,
        }
    }
    for (k, v) in social {
        activities.entry(k).or_default().social = v;
    }
    Ok(())
}

/// The original cost of the asset cards (10, 11, 12, 16) at the end of a day by card.
fn asset_balances(
    ctx: &ReadCtx<'_>,
    org: &Id,
    date: NaiveDate,
) -> Result<BTreeMap<String, Amount>> {
    let mut out = BTreeMap::new();
    for prefix in ["10", "11", "12"] {
        if ctx.account(prefix)?.is_none() {
            continue;
        }
        for r in ctx.account_balance(
            org,
            &AccountQuery::new(prefix).by_subconto(1),
            MomentBound::end_of_day(date),
        )? {
            if let Some(c) = &r.sub[0] {
                *out.entry(c.clone()).or_default() += r.net();
            }
        }
    }
    Ok(out)
}

fn net_at(ctx: &ReadCtx<'_>, org: &Id, prefixes: &[&str], date: NaiveDate) -> Result<Amount> {
    let mut v = Amount::ZERO;
    for p in prefixes {
        if ctx.account(p)?.is_some() {
            v += ctx.account_net(org, &AccountQuery::new(p), MomentBound::end_of_day(date))?;
        }
    }
    Ok(v)
}

/// The stocks of section 3 (гр. 11–16), section 7 and the non-current assets of section 8.
fn balances(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
    entries: &[StoredGlEntry],
    s: &mut Survey,
    a: &mut Attrs,
) -> Result<()> {
    let before = from
        .pred_opt()
        .ok_or_else(|| Error::internal(format!("немає дня перед {from}")))?;
    // The start of the year, including the balances entered in the year.
    let opening = |p: &[&str]| -> Amount {
        entries.iter().fold(Amount::ZERO, |v, e| {
            let g = &e.entry;
            match opening_side(g) {
                Some(OpeningSide::Debit) if starts_any(&g.dr, p) => v + g.amount,
                Some(OpeningSide::Credit) if starts_any(&g.cr, p) => v - g.amount,
                _ => v,
            }
        })
    };
    let pair = |p: &[&str]| -> Result<(Amount, Amount)> {
        Ok((
            net_at(ctx, org, p, before)? + opening(p),
            net_at(ctx, org, p, to)?,
        ))
    };
    s.wip = pair(&["23", "25"])?;
    s.finished = pair(&["26", "27"])?;
    s.goods = pair(&["281", "282", "283", "284"])?;
    s.materials_stock = pair(&["20", "22"])?;
    // Section 8: the balances by card and the movements of the year.
    let chart = ctx.chart()?;
    for (date, start) in [(before, true), (to, false)] {
        for prefix in ["10", "11", "12", "16", "13", "15", "286"] {
            if ctx.account(prefix)?.is_none() {
                continue;
            }
            for r in ctx.account_balance(
                org,
                &AccountQuery::new(prefix).by_subconto(1),
                MomentBound::end_of_day(date),
            )? {
                let row = asset_row(ctx, a, &chart, &r.account, &r.sub[0])?;
                let m = s.assets.entry(row).or_default();
                let wear = r.account.starts_with(engine::acc::DEPRECIATION.code());
                let v = if wear { r.cr - r.dr } else { r.dr - r.cr };
                match (wear, start) {
                    (false, true) => m.start += v,
                    (false, false) => m.end += v,
                    (true, true) => m.wear_start += v,
                    (true, false) => m.wear_end += v,
                }
            }
        }
    }
    // The kind of a disposal by document: a transfer to 286 or a sale (943) is продаж, 976 is
    // ліквідація.
    let mut kinds: HashMap<Id, &'static str> = HashMap::new();
    for e in entries {
        let g = &e.entry;
        if is_asset(&g.cr) {
            if starts_any(&g.dr, &["286", "943"]) {
                kinds.insert(e.recorder_id, "SALE");
            } else if g
                .dr
                .starts_with(engine::acc::NONCURRENT_ASSET_WRITE_OFF.code())
            {
                kinds.entry(e.recorder_id).or_insert("LIQUIDATION");
            }
        }
    }
    for e in entries {
        let g = &e.entry;
        // The balances entered in the year belong to the start of the year.
        if let Some(side) = opening_side(g) {
            let (account, sub, v) = match side {
                OpeningSide::Debit => (&g.dr, &g.dr_sub[0], g.amount),
                OpeningSide::Credit => (&g.cr, &g.cr_sub[0], Amount::ZERO - g.amount),
            };
            if is_asset(account) || account.starts_with(engine::acc::DEPRECIATION.code()) {
                let row = asset_row(ctx, a, &chart, account, sub)?;
                let m = s.assets.entry(row).or_default();
                if account.starts_with(engine::acc::DEPRECIATION.code()) {
                    m.wear_start -= v;
                } else {
                    m.start += v;
                }
            }
            continue;
        }
        if g.dr.starts_with(engine::acc::FINANCIAL_RESULTS.code())
            || g.cr.starts_with(engine::acc::FINANCIAL_RESULTS.code())
        {
            continue;
        }
        let revaluation = |acc: &str| starts_any(acc, &["411", "412", "975"]);
        if is_asset(&g.dr) && !is_asset_same_kind(&g.cr, &g.dr) {
            let row = asset_row(ctx, a, &chart, &g.dr, &g.dr_sub[0])?;
            let card = a.asset(ctx, &g.dr_sub[0], &g.dr)?;
            let m = s.assets.entry(row).or_default();
            if revaluation(&g.cr) {
                m.revaluation += g.amount;
            } else {
                m.received += g.amount;
                if !card.used && !g.dr.starts_with(engine::acc::CAPITAL_INVESTMENTS.code()) {
                    m.received_new += g.amount;
                }
            }
        }
        if is_asset(&g.cr) && !is_asset_same_kind(&g.dr, &g.cr) {
            let row = asset_row(ctx, a, &chart, &g.cr, &g.cr_sub[0])?;
            let m = s.assets.entry(row).or_default();
            if revaluation(&g.dr) {
                m.revaluation -= g.amount;
            } else {
                m.disposed += g.amount;
                match kinds.get(&e.recorder_id) {
                    Some(&"SALE") if !g.cr.starts_with(engine::acc::CAPITAL_INVESTMENTS.code()) => {
                        m.sold += g.amount
                    }
                    Some(&"LIQUIDATION")
                        if !g.cr.starts_with(engine::acc::CAPITAL_INVESTMENTS.code()) =>
                    {
                        m.liquidated += g.amount
                    }
                    _ => {}
                }
            }
        }
        // The depreciation accrued (гр. 14 / 13): the credit of 13 for the year, the capitalised
        // too, without the revaluation of the wear (the impairment, Дт 972, is no depreciation).
        if g.cr.starts_with(engine::acc::DEPRECIATION.code())
            && !starts_any(&g.dr, &["13", "972"])
            && !revaluation(&g.dr)
            && !is_asset(&g.dr)
        {
            let row = asset_row(ctx, a, &chart, &g.cr, &g.cr_sub[0])?;
            s.assets.entry(row).or_default().depreciation += g.amount;
        }
    }
    Ok(())
}

/// Whether `account` is one of the original cost or investment accounts of section 8.
fn is_asset(account: &str) -> bool {
    starts_any(account, &["10", "11", "12", "15", "16", "286"])
}

/// Whether a move is between accounts of the same kind (a transfer from 15 to 10 is a receipt on 10
/// and a disposal from 15; a transfer between sub-accounts of 10 is not a receipt).
fn is_asset_same_kind(other: &str, account: &str) -> bool {
    let group = |a: &str| -> &'static str {
        if a.starts_with("15") {
            "15"
        } else if a.starts_with("286") {
            "286"
        } else if starts_any(a, &["10", "11", "12", "16"]) {
            "assets"
        } else {
            ""
        }
    };
    let g = group(account);
    !g.is_empty() && group(other) == g
}

/// The section 8 row for a ledger side: capital investments (15) go to 1400, assets held for sale
/// (286) to 1500, accumulated depreciation (13) to the row of its card, and assets to the row of
/// the kind on the card.
fn asset_row(
    ctx: &ReadCtx<'_>,
    a: &mut Attrs,
    chart: &Chart,
    account: &str,
    sub: &Option<String>,
) -> Result<String> {
    if account.starts_with(engine::acc::CAPITAL_INVESTMENTS.code()) {
        return Ok("1400".into());
    }
    if account.starts_with(engine::acc::ASSETS_HELD_FOR_SALE.code()) {
        return Ok("1500".into());
    }
    let has_card = chart
        .get(account)
        .is_some_and(|acc| acc.subconto_index(engine::assets::FIXED_ASSET).is_some());
    let sub = if has_card { sub } else { &None };
    if account.starts_with(engine::acc::DEPRECIATION.code()) && sub.is_none() {
        let by = match account.get(..3) {
            Some(a) if acc::INTANGIBLE_ASSET_AMORTIZATION.is(a) => "1300",
            Some(a) if acc::BIOLOGICAL_ASSET_DEPRECIATION.is(a) => "1170",
            Some(a) if acc::INVESTMENT_PROPERTY_DEPRECIATION.is(a) => "1200",
            Some(a) if acc::OTHER_TANGIBLE_ASSET_DEPRECIATION.is(a) => "1190",
            _ => "1140",
        };
        return Ok(by.into());
    }
    if account.starts_with(engine::acc::LONG_TERM_BIOLOGICAL_ASSETS.code()) {
        return Ok(
            if account.starts_with(engine::acc::PLANT_BIOLOGICAL_ASSETS_AT_FAIR_VALUE.code())
                || account.starts_with(engine::acc::PLANT_BIOLOGICAL_ASSETS_AT_COST.code())
            {
                "1170".into()
            } else {
                "1180".into()
            },
        );
    }
    let card = a.asset(ctx, sub, account)?;
    Ok(asset_rows(card.kind).0.to_string())
}

/// The КВЕД classes that have anything in section 3, the main class first.
pub fn ordered_kveds(s: &Survey) -> Vec<String> {
    let mut v: Vec<String> = s
        .activities
        .iter()
        .filter(|(_, a)| a.has_values())
        .map(|(k, _)| k.clone())
        .collect();
    let set: BTreeSet<String> = v.iter().cloned().collect();
    if !s.main_kved.0.is_empty() && !set.contains(&s.main_kved.0) {
        v.push(s.main_kved.0.clone());
    }
    v.sort_by_key(|k| (k != &s.main_kved.0, k.clone()));
    v
}

impl Activity {
    pub fn has_values(&self) -> bool {
        [
            self.revenue,
            self.own_use,
            self.own_invest,
            self.capex,
            self.materials,
            self.subcontract,
            self.depreciation,
            self.labor,
            self.social,
        ]
        .iter()
        .any(|v| !v.is_zero())
            || self.worker_days.values().any(|v| !v.is_zero())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn amt(v: &str) -> Amount {
        v.parse().unwrap()
    }

    /// A КВЕД class: its code, гр. 9 and гр. 9 by person.
    type Class<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)]);

    fn classes(pay: &[Class<'_>]) -> BTreeMap<String, Activity> {
        pay.iter()
            .map(|(k, labor, people)| {
                let act = Activity {
                    labor: amt(labor),
                    labor_by_person: people
                        .iter()
                        .map(|(p, v)| (p.to_string(), amt(v)))
                        .collect(),
                    ..Default::default()
                };
                (k.to_string(), act)
            })
            .collect()
    }

    fn social_of(acts: &BTreeMap<String, Activity>) -> Vec<(String, Amount)> {
        acts.iter().map(|(k, a)| (k.clone(), a.social)).collect()
    }

    /// The example of `enterprise-survey-it-company-2026`: the gig specialist of 62.02 gets 12 ×
    /// 1 902,34 = 22 828,08 by person; the manual entry of 160 482,52 without an employee goes by
    /// the pay of the employees without a known contribution, all of it to 62.01.
    #[test]
    fn social_by_person_then_the_rest_by_the_pay_not_covered() {
        let mut acts = classes(&[
            ("62.01", "4735000", &[("s1", "4690000"), ("cph", "45000")]),
            ("62.02", "960000", &[("gig", "960000")]),
        ]);
        let by_person = BTreeMap::from([("gig".to_string(), amt("22828.08"))]);
        spread_social(
            &mut acts,
            &by_person,
            amt("160482.52"),
            &BTreeMap::new(),
            "62.01",
        )
        .unwrap();
        assert_eq!(
            social_of(&acts),
            vec![
                ("62.01".to_string(), amt("160482.52")),
                ("62.02".to_string(), amt("22828.08")),
            ]
        );
    }

    /// Without employees, the split is in proportion to гр. 9: 183 310,60 × 960 000 / 5 695 000 =
    /// 30 900,4699 → 30 900,47; 62.01 gets 152 410,13.
    #[test]
    fn social_without_persons_by_the_pay() {
        let mut acts = classes(&[("62.01", "4735000", &[]), ("62.02", "960000", &[])]);
        spread_social(
            &mut acts,
            &BTreeMap::new(),
            amt("183310.60"),
            &BTreeMap::new(),
            "62.01",
        )
        .unwrap();
        assert_eq!(
            social_of(&acts),
            vec![
                ("62.01".to_string(), amt("152410.13")),
                ("62.02".to_string(), amt("30900.47")),
            ]
        );
    }

    /// An employee in two classes is split by their pay in each; an employee without pay goes to
    /// the class on their card.
    #[test]
    fn social_of_a_person_follows_his_pay() {
        let mut acts = classes(&[
            ("10.71", "300", &[("w", "300")]),
            ("49.41", "100", &[("w", "100")]),
        ]);
        let by_person = BTreeMap::from([("w".to_string(), amt("88")), ("x".to_string(), amt("5"))]);
        let homes = BTreeMap::from([("x".to_string(), "49.41".to_string())]);
        spread_social(&mut acts, &by_person, Amount::ZERO, &homes, "10.71").unwrap();
        assert_eq!(
            social_of(&acts),
            vec![
                ("10.71".to_string(), amt("66")),
                ("49.41".to_string(), amt("27"))
            ]
        );
    }

    /// A document with employees is split by their contributions; a document without them, or with
    /// contributions of both signs, goes to the rest.
    #[test]
    fn social_of_documents_by_person() {
        let (d1, d2, d3) = (Id::new(), Id::new(), Id::new());
        let social = BTreeMap::from([(d1, amt("300")), (d2, amt("50")), (d3, amt("10"))]);
        let persons = BTreeMap::from([
            (
                d1,
                BTreeMap::from([("a".to_string(), amt("200")), ("b".to_string(), amt("100"))]),
            ),
            (
                d3,
                BTreeMap::from([("a".to_string(), amt("20")), ("b".to_string(), amt("-10"))]),
            ),
        ]);
        let (by_person, rest) = social_by_person(&social, &persons).unwrap();
        assert_eq!(
            by_person,
            BTreeMap::from([("a".to_string(), amt("200")), ("b".to_string(), amt("100"))])
        );
        assert_eq!(rest, amt("60"));
    }

    #[test]
    fn asset_moves_between_kinds() {
        assert!(is_asset_same_kind("104", "1041"));
        assert!(!is_asset_same_kind("152", "104"));
        assert!(is_asset_same_kind("152", "154"));
        assert!(!is_asset_same_kind("631", "104"));
    }
}
