//! The master data of the volume layer: the profile of every template (how many customers,
//! suppliers, goods, services, warehouses, divisions and people a full database has) and the setup
//! parts that create them in the **core** catalogs and publish them to other modules through the
//! session contract `engine::demo::vol` (appendix B):
//!
//! | Key | What |
//! |---|---|
//! | `vol.customers` | [`VolCustomer`]: the counterparty, its sale contract, kind, payment term and profile, Zipf-like weight, discount |
//! | `vol.suppliers` | [`VolSupplier`]: the counterparty, its purchase contract, kind, the goods group it supplies, the term, a nonresident's currency |
//! | `vol.items` | [`VolItem`]: goods (trade, retail), materials and products (production; the kind is on the card: `GOODS`, `MATERIAL`, `PRODUCT`) |
//! | `vol.services` | [`VolService`]: services; with `price > 0` they are sold to customers, with `price = 0` only bought from suppliers (`cost`) |
//! | `vol.staff` | [`VolStaff`]: the people employed **before** the calendar starts; `kind` is labour contract, gig specialist (no position on the card: `position` names the work, `salary` is the monthly rate of the acts) or civil contract |
//! | `wh.vol.<n>`, `division.vol.<n>`, `bank.second` | the volume warehouses, divisions and the second bank account |
//! | `opening.stock`, `opening.cash`, `opening.settlements` | the opening balance rows of the volume objects: the goods and materials in stock, the money on `bank.second` and a year of the volume people's pay on `bank.current` (the story's payroll pays everybody), the debts owed by some customers and to some suppliers |
//! | `vol.receivables`, `vol.payables` | the opening debts as [`Receivable`] / [`Payable`] whose `doc` is the opening document (pay them by counterparty and contract, since there is no document to pay «на підставі») |
//! | `vol.people.next`, `vol.companies.next` | the generator counters (`generators::people::person`, `generators::companies::company`): a module that creates more people (hires) or companies takes the next number and stores it back, so names and codes stay unique |
//!
//! The counts are those of the profile, scaled to the mode ([`Demo::scaled`]: `SMOKE` is 1/10, at
//! least one of each kind). Everything is drawn from named [`Demo::rng`] streams in creation order,
//! so a database is a pure function of the template, the mode and `GEN_VERSION`.
//!
//! The story's opening part of the template appends the opening rows ([`append_opening`]); with
//! volume off, the lists are empty and the opening document is the story's byte for byte. The
//! volume rows are balanced through 441 «Нерозподілений прибуток» (the result of the years before
//! the database, like the story's equity; 401 for a sole proprietor).

pub mod fop3;
pub mod it_diia;
pub mod production;
pub mod retail;
pub mod trade;

use chrono::NaiveDate;
use engine::core_catalogs::{CounterpartyData, ItemData, ItemKind};
use engine::demo::generators::{companies, people, requisites};
use engine::demo::vol::{
    self, CustomerKind, PayProfile, Payable, Receivable, StaffKind, SupplierKind, VolCustomer,
    VolItem, VolService, VolStaff, VolSupplier,
};
use engine::demo::{Demo, DemoRng, Volume, id_of};
use engine::prelude::*;
use engine::typed::TypedRow;

use super::cards::*;

/// The session counter of the people generator.
pub const PEOPLE_NEXT: &str = "vol.people.next";
/// The session counter of the companies generator.
pub const COMPANIES_NEXT: &str = "vol.companies.next";
/// The last date the multi-year rates are seeded to ([`rates_of_month`]).
const RATES_THROUGH: &str = "vol.rates.through";
/// The opening debts waiting for the opening document ([`append_opening`]).
const OPENING_DUES: &str = "vol.opening.dues";
/// The money for the pay of the volume people on the current account: 13 months of the salary
/// with the employer's ЄСВ (22 %, rounded up), per mille of the salary.
const PAYROLL_RESERVE: u32 = 13 * 1250;

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    trade::register(m);
    retail::register(m);
    production::register(m);
    fop3::register(m);
    it_diia::register(m);
}

// ---- the profile ---------------------------------------------------------------------------

/// A group of goods (or of materials, of products) with its products and their packs.
pub struct Group {
    pub name: &'static str,
    /// The card's kind: goods, a material, a product.
    pub kind: ItemKind,
    /// The trade margin over the cost, per mille.
    pub margin: u32,
    pub products: &'static [Product],
    /// The packs a product of the group is sold in ([`Product::packs`] — its own ones).
    pub variants: &'static [Variant],
}

/// A product of a group ([`p`]).
pub struct Product {
    pub name: &'static str,
    /// The cost of the base pack in kopecks.
    pub cost: i64,
    /// УКТ ЗЕД (10 digits) of this product: the tax invoice names the code of the goods (пп. «і»
    /// п. 201.1 ПКУ), and the products of one group of a shop have different ones. The codes are
    /// those of the tariff of Закон № 2697-IX (checked by the reference «Довідка по товару
    /// УКТЗЕД»).
    pub uktzed: &'static str,
    /// The code of the second pack where the tariff tells the packs apart by the weight (the tea
    /// over 3 kg, the instant coffee over 10 kg).
    pub bulk: Option<&'static str>,
    /// The packs of the product instead of the group's.
    pub packs: Option<&'static [Variant]>,
}

/// A product with its cost in kopecks and УКТ ЗЕД.
pub const fn p(name: &'static str, cost: i64, uktzed: &'static str) -> Product {
    Product {
        name,
        cost,
        uktzed,
        bulk: None,
        packs: None,
    }
}

impl Product {
    /// With the code of the second pack.
    pub const fn bulk(self, code: &'static str) -> Product {
        Product {
            bulk: Some(code),
            ..self
        }
    }

    /// With its own packs.
    pub const fn packs(self, packs: &'static [Variant]) -> Product {
        Product {
            packs: Some(packs),
            ..self
        }
    }

    /// The packs of the product in `group`.
    fn variants(&self, group: &Group) -> &'static [Variant] {
        match self.packs {
            Some(own) => own,
            None => group.variants,
        }
    }

    /// УКТ ЗЕД of the pack `v`.
    fn code(&self, v: usize) -> &'static str {
        match self.bulk {
            Some(bulk) if v > 0 => bulk,
            _ => self.uktzed,
        }
    }

    /// The name of the pack `v` of the product: «Чай чорний цейлонський у мішках».
    fn name(&self, variant: &Variant) -> String {
        format!("{} {}", self.name, variant.suffix)
            .trim()
            .to_string()
    }
}

/// A pack of a product: name suffix, unit, quantity multiple and unit cost relative to the base
/// cost (per mille).
pub struct Variant {
    pub suffix: &'static str,
    pub unit: &'static str,
    pub pack: u32,
    pub factor: u32,
}

/// A service: name, code (ДКПП / КВЕД class), sale price and purchase cost without VAT in hryvnias
/// (`price = 0`: a service that is only bought).
pub struct ServiceSpec {
    pub name: &'static str,
    pub code: &'static str,
    pub price: i64,
    pub cost: i64,
}

/// A position of a division: how many people, their pay, the expense account of the card.
pub struct PositionSpec {
    pub code: &'static str,
    pub name: &'static str,
    /// Класифікатор професій ДК 003:2010 (графа 14 of Д5; перевірити за змінами).
    pub classifier: &'static str,
    pub count: u32,
    /// Monthly salary (or the monthly rate of a gig specialist, a contractor), hryvnias.
    pub pay: (i64, i64),
    pub account: &'static str,
    /// The share of women, per mille.
    pub female: u32,
    pub kind: StaffKind,
}

/// A division of the volume layer with its positions.
pub struct DivisionSpec {
    pub name: &'static str,
    pub kind: DivisionKind,
    pub positions: &'static [PositionSpec],
}

/// The profile of a template at full scale.
pub struct Profile {
    /// The key of the template's streams and generators (the template code).
    pub template: &'static str,
    pub customers: &'static [(CustomerKind, u32)],
    pub suppliers: &'static [(SupplierKind, u32)],
    /// The number of goods (materials, products) and the groups they are drawn from (round
    /// robin, so every group is present at any scale).
    pub items: u32,
    pub groups: &'static [Group],
    pub services: &'static [ServiceSpec],
    pub warehouses: &'static [&'static str],
    pub divisions: &'static [DivisionSpec],
    /// The currencies of the nonresident customers and suppliers, in turn.
    pub currencies: &'static [&'static str],
    /// Payment terms in days: the customers' (drawn) and the suppliers'.
    pub customer_terms: &'static [u32],
    pub supplier_terms: &'static [u32],
    /// The money on `bank.second` on the opening date, in hryvnias (0 means no second account).
    pub money: i64,
    /// Per mille of the customers that owe on the opening date, of the suppliers we owe.
    pub debtors: u32,
    pub creditors: u32,
    /// The range of an opening debt with VAT, hryvnias.
    pub debt: (i64, i64),
    /// The opening stock of an item: packs.
    pub stock_packs: (u32, u32),
    /// The VAT rate of the items (20 %; «Звільнено» for a non-payer).
    pub vat_rate: engine::vat::VatRate,
}

impl Profile {
    /// The people on the labour contracts at the start, at the scale of `volume` (the
    /// organization card counts them).
    pub fn employees(&self, volume: Volume) -> u32 {
        self.divisions
            .iter()
            .flat_map(|d| d.positions)
            .filter(|p| p.kind == StaffKind::Staff)
            .map(|p| volume.scaled(p.count))
            .sum()
    }
}

/// What the organization brings to the generation.
pub struct Org {
    /// The organization is a VAT payer (opening debts carry VAT).
    pub vat_payer: bool,
}

// ---- the generation ------------------------------------------------------------------------

/// Creates the master data of `profile` and publishes it (see the module documentation).
pub fn seed(demo: &mut Demo<'_, '_>, profile: &Profile, org: &Org) -> Result<()> {
    let opening = demo.today_of_run();
    let second = bank_second(demo, profile)?;
    for ((n, name), role_no) in profile.warehouses.iter().enumerate().zip(1u32..) {
        let w = WarehouseData::F;
        let address = format!("м. Київ, {}", warehouse_street(n));
        let wh = demo.catalog(
            Warehouse::CODE,
            name,
            Body::new()
                .set(w.kind, WarehouseKind::Wholesale)
                .set(w.address, Address::from_text(address))
                .into(),
        )?;
        demo.set_ref(&vol::role("wh", role_no), wh);
    }
    let items = items(demo, profile)?;
    let services = services(demo, profile)?;
    let customers = customers(demo, profile, opening)?;
    let suppliers = suppliers(demo, profile, &items, opening)?;
    let staff = staff(demo, profile, opening)?;
    // The story's routines for the whole organization (payroll, taxes) pay the volume employees
    // from the current account too, so the money for a year of their pay is there before the volume
    // flows bring their income.
    let reserve = staff
        .iter()
        .filter(|s| s.kind == StaffKind::Staff)
        .try_fold(Amount::ZERO, |sum, s| {
            Ok::<_, Error>(sum + per_mille(s.salary, PAYROLL_RESERVE)?)
        })?;
    if let Some(current) = demo.find_ref("bank.current")
        && !reserve.is_zero()
    {
        // Up to whole thousands of hryvnias (the reserve is positive).
        let thousand = Amount::from_int(1000).to_scaled();
        let reserve =
            Amount::from_scaled((reserve.to_scaled() + thousand - 1) / thousand * thousand);
        demo.push(vol::OPENING_CASH, money_row(current, reserve).into_value())?;
    }
    demo.vol_set(&items)?;
    demo.vol_set(&services)?;
    demo.vol_set(&customers)?;
    demo.vol_set(&suppliers)?;
    demo.vol_set(&staff)?;
    opening_rows(
        demo, profile, org, second, &items, &customers, &suppliers, opening,
    )
}

/// The next number of a generator counter (and the counter moved on).
pub fn next(demo: &mut Demo<'_, '_>, key: &str) -> Result<u32> {
    let n = demo
        .get(key)
        .and_then(Value::as_u64)
        // saturate: demo database: the generator's own value, not an accounting fact
        .and_then(|n| u32::try_from(n).ok())
        // saturate: demo database: the generator's own value, not an accounting fact
        .unwrap_or(0);
    demo.put(key, n + 1)?;
    Ok(n)
}

const WAREHOUSE_STREETS: [&str; 4] = [
    "вул. Логістична, 8",
    "вул. Промислова, 14",
    "вул. Складська, 40",
    "просп. Транспортний, 3",
];

fn warehouse_street(n: usize) -> &'static str {
    WAREHOUSE_STREETS[n % WAREHOUSE_STREETS.len()]
}

/// The second bank account of the organization (`bank.second`) in a fictional bank.
fn bank_second(demo: &mut Demo<'_, '_>, profile: &Profile) -> Result<Option<Id>> {
    if profile.money <= 0 {
        return Ok(None);
    }
    let iban = requisites::iban(99_999);
    let mfo = kernel::requisites::iban_bank_code(&iban)
        .ok_or_else(|| Error::internal(format!("демо: IBAN другого рахунку «{iban}» без МФО")))?;
    let org = demo.org;
    let id = demo.catalog(
        BankAccount::CODE,
        "Поточний рахунок у АТ «Приклад Банк»",
        bank_account(
            org,
            &iban,
            "АТ «Приклад Банк»",
            Some(&mfo),
            BankAccountKind::Current,
        )
        .into(),
    )?;
    demo.set_ref(vol::BANK_SECOND, id);
    Ok(Some(id))
}

/// The Zipf-like weight of the rank `r` (0 the first): about half of the sales go to the first
/// 20 of 300.
fn zipf(rank: usize) -> u32 {
    // saturate: demo database: the generator's own value, not an accounting fact
    u32::try_from(100_000 / rank.saturating_add(2)).unwrap_or(1)
}

/// An amount in hryvnias.
fn uah(hryvnias: i64) -> Amount {
    Amount::from_int(hryvnias)
}

/// `amount × per_mille / 1000`, rounded to kopecks.
///
/// Computed in whole kopecks and rounded once, half away from zero (`kernel::ROUNDING`), as a
/// decimal product would be: `kernel::Fraction` takes no share above one, and a mark-up or the
/// reserve is more than a thousand per mille.
fn per_mille(amount: Amount, per_mille: u32) -> Result<Amount> {
    let product = i128::from(amount.to_scaled()) * i128::from(per_mille);
    let (q, r) = (product / 1000, product % 1000);
    let q = if r.abs() * 2 >= 1000 {
        q + product.signum()
    } else {
        q
    };
    i64::try_from(q)
        .map(Amount::from_scaled)
        .map_err(|e| Error::internal(format!("демо: частка {per_mille} ‰ від {amount}: {e}")))
}

/// The goods (materials, products) of the profile: round robin over the groups, taking the products
/// of a group in turn, with every pack of a product.
fn items(demo: &mut Demo<'_, '_>, profile: &Profile) -> Result<Vec<VolItem>> {
    let total = usize::try_from(demo.scaled(profile.items)).map_err(Error::internal)?;
    // Every (group, product, variant), interleaved by group.
    let mut by_group: Vec<Vec<(usize, usize, usize)>> = Vec::new();
    for (g, group) in profile.groups.iter().enumerate() {
        let mut rows = Vec::new();
        for v in 0..group.variants.len() {
            for p in 0..group.products.len() {
                rows.push((g, p, v));
            }
        }
        by_group.push(rows);
    }
    let mut order = Vec::new();
    // saturate: demo database: the generator's own value, not an accounting fact
    let longest = by_group.iter().map(Vec::len).max().unwrap_or(0);
    for i in 0..longest {
        for rows in &by_group {
            if let Some(r) = rows.get(i) {
                order.push(*r);
            }
        }
    }
    order.truncate(total);
    let mut rng = demo.rng("demo.items");
    let ranks = rng.permutation(order.len());
    let mut out = Vec::new();
    for (i, (g, p, v)) in order.into_iter().enumerate() {
        let group = &profile.groups[g];
        let product = &group.products[p];
        let variant = &product.variants(group)[v];
        let name = product.name(variant);
        let unit = demo.by_code(Unit::CODE, variant.unit)?;
        // The cost drifts ±10 % around the product's base cost.
        let drift = rng.range_u32(900, 1100);
        let kopecks = product.cost * i64::from(variant.factor) / 1000 * i64::from(drift) / 1000;
        let cost = Amount::from_scaled(kopecks.max(100));
        let price = per_mille(cost, 1000 + group.margin + rng.range_u32(0, 40))?;
        let sku = format!("V{:02}-{:04}", g + 1, i + 1);
        let f = ItemData::F;
        // The price of the card as the amount it was written as (`"123.45"`).
        let data = Body::new()
            .set(f.kind, group.kind)
            .set(f.unit, Ref::new(unit))
            .set(f.uktzed, product.code(v).into())
            .set(f.vat_rate, profile.vat_rate)
            .form(
                f.default_price,
                Price::new(price.decimal()),
                engine::typed::NumForm::Fixed(2),
            )
            .set(f.sku, sku);
        let item = demo.catalog(Item::CODE, &name, data.into())?;
        out.push(VolItem {
            item,
            group: group.name.to_string(),
            price,
            cost,
            pack: Qty::from_int(i64::from(variant.pack)),
            weight: zipf(ranks[i]),
        });
    }
    Ok(out)
}

/// The profile's services (all of them, at any scale: a dozen cards).
fn services(demo: &mut Demo<'_, '_>, profile: &Profile) -> Result<Vec<VolService>> {
    let unit = demo.by_code(Unit::CODE, "service")?;
    let f = ItemData::F;
    let mut out = Vec::new();
    for (i, s) in profile.services.iter().enumerate() {
        let mut data = Body::new()
            .set(f.kind, ItemKind::Service)
            .set(f.unit, Ref::new(unit))
            .set(f.vat_rate, profile.vat_rate)
            .set(f.dkpp, s.code.into())
            .set(f.uktzed, s.code.into());
        if s.price > 0 {
            // The price of the card as the amount it was written as (`"1200.00"`).
            let price = Price::new(uah(s.price).decimal());
            data = data.form(f.default_price, price, engine::typed::NumForm::Fixed(2));
        }
        let item = demo.catalog(Item::CODE, s.name, data.into())?;
        out.push(VolService {
            item,
            group: if s.price > 0 { "SALE" } else { "PURCHASE" }.to_string(),
            price: uah(s.price),
            cost: uah(s.cost),
            weight: zipf(i),
        });
    }
    Ok(out)
}

/// The cities of the nonresidents: country, city, legal form of a company.
const ABROAD: [(&str, &str, &str); 10] = [
    ("GB", "London", "Ltd"),
    ("US", "New York", "Inc."),
    ("DE", "Berlin", "GmbH"),
    ("PL", "Warszawa", "Sp. z o.o."),
    ("NL", "Amsterdam", "B.V."),
    ("IE", "Dublin", "Ltd"),
    ("EE", "Tallinn", "OÜ"),
    ("CZ", "Praha", "s.r.o."),
    ("CA", "Toronto", "Inc."),
    ("SE", "Stockholm", "AB"),
];

/// A counterparty of the volume layer: the card and its data (the role of the generator
/// number is the order of creation).
struct Party {
    id: Id,
    nonresident: bool,
}

fn party(demo: &mut Demo<'_, '_>, profile: &Profile, kind: PartyKind) -> Result<Party> {
    let t = profile.template;
    match kind {
        PartyKind::Legal { vat_payer } => {
            let n = next(demo, COMPANIES_NEXT)?;
            let form = match n % 10 {
                0..=6 => companies::Form::Tov,
                7 | 8 => companies::Form::Pp,
                _ => companies::Form::Prat,
            };
            let c = companies::company(t, n, form, vat_payer);
            let f = CounterpartyData::F;
            let data = Body::new()
                .set(f.kind, CounterpartyKind::Legal)
                .set(f.edrpou, c.edrpou.clone())
                .set(f.vat_payer, vat_payer)
                .set(f.iban, c.iban.clone())
                .set(f.address, Address::from_text(c.address.text()))
                .set(f.full_name, c.full_name())
                .opt(f.ipn, vat_payer.then(|| c.ipn.clone()));
            let id = demo.catalog(Counterparty::CODE, &c.name(), data.into())?;
            Ok(Party {
                id,
                nonresident: false,
            })
        }
        PartyKind::Fop => {
            let n = next(demo, PEOPLE_NEXT)?;
            let sex = if n % 2 == 0 {
                people::Sex::Male
            } else {
                people::Sex::Female
            };
            let on = demo.today_of_run();
            let p = people::person(t, n, sex, on, 25..=60);
            let mut rng = DemoRng::from_key(&[t, "demo.fop.address", &n.to_string()]);
            let address = engine::demo::generators::addresses::address(&mut rng);
            let f = CounterpartyData::F;
            let id = demo.catalog(
                Counterparty::CODE,
                &format!("ФОП {}", p.full_name()),
                Body::new()
                    .set(f.kind, CounterpartyKind::Fop)
                    .set(f.edrpou, p.rnokpp.clone())
                    .set(f.vat_payer, false)
                    .set(f.iban, requisites::iban(50_000 + n))
                    .set(f.address, Address::from_text(address.text()))
                    .set(f.full_name, p.full_name())
                    .set(f.phone, p.phone.clone())
                    .into(),
            )?;
            Ok(Party {
                id,
                nonresident: false,
            })
        }
        PartyKind::Abroad => {
            let n = next(demo, COMPANIES_NEXT)?;
            let (country, city, form) =
                ABROAD[usize::try_from(n).map_err(Error::internal)? % ABROAD.len()];
            let coined = kernel::translit::latin(&companies::coined_name(t, n));
            let name = format!("{coined} {form}");
            let f = CounterpartyData::F;
            let address = format!("{} Example Street, {city}", n % 90 + 1);
            let id = demo.catalog(
                Counterparty::CODE,
                &name,
                Body::new()
                    .set(f.kind, CounterpartyKind::Nonresident)
                    .set(f.vat_payer, false)
                    .set(f.country, Code::new(country))
                    .set(f.full_name, name.clone())
                    .set(f.address, Address::from_text(address))
                    .into(),
            )?;
            Ok(Party {
                id,
                nonresident: true,
            })
        }
    }
}

#[derive(Clone, Copy)]
enum PartyKind {
    Legal { vat_payer: bool },
    Fop,
    Abroad,
}

/// The pay profiles of the customers with their shares.
const PAY_PROFILES: [(PayProfile, u32); 5] = [
    (PayProfile::Prompt, 450),
    (PayProfile::Late, 300),
    (PayProfile::Instalments, 150),
    (PayProfile::Prepay, 80),
    (PayProfile::Never, 20),
];

#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step, kept from before X1; grouping them is a separate refactor"
)]
/// The contract of a counterparty: `SALE` / `PURCHASE`, its number and term; a nonresident's
/// contract is in its currency, without VAT.
fn contract(
    demo: &mut Demo<'_, '_>,
    party: &Party,
    kind: &str,
    number: &str,
    days: u32,
    currency: Option<&str>,
    opening: NaiveDate,
    rng: &mut DemoRng,
) -> Result<Id> {
    let org = demo.org;
    let signed = opening - chrono::Duration::days(rng.range(20, 900));
    let title = match kind {
        "SALE" => "Договір поставки",
        _ => "Договір закупівлі",
    };
    let f = ContractData::F;
    let currency = match currency {
        Some(code) => Some(Ref::new(demo.by_code(Currency::CODE, code)?)),
        None => None,
    };
    let data = super::cards::contract(org, Ref::new(party.id))
        .set(f.kind, kind.into())
        .set(f.number, number.into())
        .set(f.date, signed)
        .set(f.payment_days, i64::from(days))
        .opt(f.currency, currency)
        .opt(
            f.vat_mode,
            party.nonresident.then_some(ContractVatMode::None),
        )
        .opt(
            f.supply_place_abroad,
            (party.nonresident && kind == "SALE").then_some(true),
        );
    demo.catalog(Contract::CODE, &format!("{title} № {number}"), data.into())
}

fn customers(
    demo: &mut Demo<'_, '_>,
    profile: &Profile,
    opening: NaiveDate,
) -> Result<Vec<VolCustomer>> {
    let mut kinds = Vec::new();
    for (kind, count) in profile.customers {
        for _ in 0..demo.scaled(*count) {
            kinds.push(*kind);
        }
    }
    let mut rng = demo.rng("demo.customers");
    // Mixes the kinds, so the heaviest customers include every kind.
    rng.shuffle(&mut kinds);
    let ranks = rng.permutation(kinds.len());
    let weights: Vec<u32> = PAY_PROFILES.iter().map(|p| p.1).collect();
    let mut out = Vec::new();
    let mut abroad = 0usize;
    for (i, kind) in kinds.into_iter().enumerate() {
        let p = party(
            demo,
            profile,
            match kind {
                CustomerKind::VatPayer => PartyKind::Legal { vat_payer: true },
                CustomerKind::NonPayer => PartyKind::Legal { vat_payer: false },
                CustomerKind::Fop => PartyKind::Fop,
                CustomerKind::Nonresident => PartyKind::Abroad,
            },
        )?;
        // saturate: demo database: the generator's own value, not an accounting fact
        let pay_profile = PAY_PROFILES[rng.weighted(&weights).unwrap_or(0)].0;
        let days = if pay_profile == PayProfile::Prepay {
            0
        } else {
            // saturate: demo database: the generator's own value, not an accounting fact
            *rng.pick(profile.customer_terms).unwrap_or(&14)
        };
        let currency =
            (kind == CustomerKind::Nonresident && !profile.currencies.is_empty()).then(|| {
                abroad += 1;
                profile.currencies[(abroad - 1) % profile.currencies.len()]
            });
        let number = format!("ВП-{:04}", i + 1);
        let c = contract(demo, &p, "SALE", &number, days, currency, opening, &mut rng)?;
        let rank = ranks[i];
        out.push(VolCustomer {
            cp: p.id,
            contract: c,
            kind,
            pay_days: days,
            pay_profile,
            weight: zipf(rank),
            // The heaviest customers get the deepest discounts.
            discount: match rank {
                0..=9 => 70,
                10..=29 => 50,
                30..=79 => 30,
                _ => 0,
            },
        });
    }
    Ok(out)
}

fn suppliers(
    demo: &mut Demo<'_, '_>,
    profile: &Profile,
    items: &[VolItem],
    opening: NaiveDate,
) -> Result<Vec<VolSupplier>> {
    // The item groups, in the order of the profile: every group has a supplier.
    let groups: Vec<&str> = profile
        .groups
        .iter()
        .map(|g| g.name)
        .filter(|g| items.iter().any(|i| i.group == *g))
        .collect();
    let mut rng = demo.rng("demo.suppliers");
    let mut out = Vec::new();
    let mut n = 0usize;
    let mut abroad = 0usize;
    for (kind, count) in profile.suppliers {
        let mut count = usize::try_from(demo.scaled(*count)).map_err(Error::internal)?;
        if *kind == SupplierKind::Goods {
            count = count.max(groups.len());
        }
        for k in 0..count {
            n += 1;
            let p = party(
                demo,
                profile,
                match kind {
                    SupplierKind::Nonresident => PartyKind::Abroad,
                    // One in eight service suppliers is a sole proprietor.
                    SupplierKind::Services if k % 8 == 7 => PartyKind::Fop,
                    SupplierKind::Goods | SupplierKind::Services => {
                        PartyKind::Legal { vat_payer: true }
                    }
                },
            )?;
            let group = match kind {
                SupplierKind::Services => String::new(),
                _ if groups.is_empty() => String::new(),
                // Goods suppliers cycle through the groups; the importers take the groups from the
                // end of the list (coffee, tea, spices, which a wholesaler imports).
                SupplierKind::Goods => groups[k % groups.len()].to_string(),
                SupplierKind::Nonresident => {
                    groups[groups.len() - 1 - k % groups.len()].to_string()
                }
            };
            let currency = (*kind == SupplierKind::Nonresident && !profile.currencies.is_empty())
                .then(|| {
                    abroad += 1;
                    profile.currencies[(abroad - 1) % profile.currencies.len()]
                });
            // saturate: demo database: the generator's own value, not an accounting fact
            let days = *rng.pick(profile.supplier_terms).unwrap_or(&14);
            let number = format!("ВЗ-{n:04}");
            let c = contract(
                demo, &p, "PURCHASE", &number, days, currency, opening, &mut rng,
            )?;
            out.push(VolSupplier {
                cp: p.id,
                contract: c,
                kind: *kind,
                group,
                pay_days: days,
                currency: currency.map(str::to_string),
            });
        }
    }
    Ok(out)
}

/// The divisions, the positions and the people employed before the start (hired 1–9 years
/// before the opening date, at the age 21–62 on the day of hire).
fn staff(demo: &mut Demo<'_, '_>, profile: &Profile, opening: NaiveDate) -> Result<Vec<VolStaff>> {
    let org = demo.org;
    let mut rng = demo.rng("demo.staff");
    let mut out = Vec::new();
    for (division, role_no) in profile.divisions.iter().zip(1u32..) {
        let df = DivisionData::F;
        let div = demo.catalog(
            engine::core_catalogs::Division::CODE,
            division.name,
            Body::new()
                .set(df.org, Ref::new(org))
                .set(df.kind, division.kind)
                .into(),
        )?;
        demo.set_ref(&vol::role("division", role_no), div);
        for spec in division.positions {
            let count = demo.scaled(spec.count);
            if count == 0 {
                continue;
            }
            // Uses `json!` for the position and the employee, not structures: the salary, the rate
            // and the terms are fields that mod-payroll adds to the core cards, which the demo
            // module does not see.
            let position = match demo
                .ctx
                .catalog_by_code(engine::people::POSITION, spec.code)?
            {
                Some(p) => p.id,
                None => id_of(&demo.call(
                    "catalog.save",
                    crate::rpc::catalog_save(
                        engine::people::POSITION,
                        Some(spec.code),
                        spec.name,
                        json!({"baseSalary": uah(spec.pay.0),
                               "classifierCode": spec.classifier}),
                    )?,
                )?)?,
            };
            for _ in 0..count {
                let n = next(demo, PEOPLE_NEXT)?;
                let sex = if rng.chance(spec.female) {
                    people::Sex::Female
                } else {
                    people::Sex::Male
                };
                let hired = opening - chrono::Duration::days(rng.range(30, 3300));
                let p = people::person(profile.template, n, sex, hired, 21..=55);
                let person = demo.catalog(engine::people::PERSON, &p.full_name(), p.card())?;
                let salary = rng.amount(uah(spec.pay.0), uah(spec.pay.1), uah(500));
                let mut data = json!({"org": org, "rnokpp": p.rnokpp, "person": person,
                                      "division": div, "expense": {"account": spec.account},
                                      "hireDate": hired});
                if spec.kind == StaffKind::Staff {
                    data["position"] = json!(position);
                    data["salary"] = json!(salary);
                    data["workRate"] = json!("1");
                    data["sickPayPercent"] = json!("100");
                }
                // mod-payroll writes the card's kind of employment from the kind it takes (its card
                // filler).
                demo.leave(&spec.kind)?;
                let employee = demo.catalog(engine::people::EMPLOYEE, &p.full_name(), data)?;
                out.push(VolStaff {
                    employee,
                    person,
                    division: div,
                    position,
                    salary,
                    hired,
                    kind: spec.kind,
                    dismissed: None,
                });
            }
        }
    }
    Ok(out)
}

/// The rows of the opening balances of the volume objects (`opening.stock`, `opening.cash`,
/// `opening.settlements`) and the opening debts waiting for the opening document.
#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step, kept from before X1; grouping them is a separate refactor"
)]
fn opening_rows(
    demo: &mut Demo<'_, '_>,
    profile: &Profile,
    org: &Org,
    second: Option<Id>,
    items: &[VolItem],
    customers: &[VolCustomer],
    suppliers: &[VolSupplier],
    opening: NaiveDate,
) -> Result<()> {
    let mut rng = demo.rng("demo.opening");
    if !items.is_empty() && profile.stock_packs.1 > 0 {
        let main = demo
            .find_ref("wh.main")
            .or_else(|| demo.find_ref("wh.raw"))
            .or_else(|| demo.find_ref(&vol::role("wh", 1)));
        if let Some(wh) = main {
            for item in items {
                let kind = demo
                    .ctx
                    .catalog_item_of(Item::CODE, &item.item)?
                    .data
                    .read(ItemData::F.kind)?;
                // The products are baked every day, so there is no stock of them on the opening
                // date.
                if kind == Some(ItemKind::Product) {
                    continue;
                }
                let packs = rng.range_u32(profile.stock_packs.0, profile.stock_packs.1);
                let qty = Qty::from_scaled(item.pack.to_scaled() * i64::from(packs));
                let amount = Amount::new(
                    (qty.decimal() * item.cost.decimal())
                        .round_dp_with_strategy(2, kernel::ROUNDING),
                );
                let st = StockLine::F;
                let row = Body::new()
                    .set(st.warehouse, Ref::new(wh))
                    .set(st.item, Ref::new(item.item))
                    .set(st.qty, qty)
                    .set(st.amount, amount)
                    .opt(
                        st.account,
                        (kind == Some(ItemKind::Material)).then(|| acc::RAW_MATERIALS.account()),
                    );
                demo.push(vol::OPENING_STOCK, row.into_value())?;
            }
        }
    }
    if let Some(bank) = second {
        demo.push(
            vol::OPENING_CASH,
            money_row(bank, uah(profile.money)).into_value(),
        )?;
    }
    // The VAT within an amount that includes VAT at 20 %, by the shared rule of kernel::vat
    // (vat-formula).
    let vat_of = |amount: Amount, vat: bool| {
        if vat {
            kernel::GrossAmount::from_amount(amount)
                .split_vat(kernel::Percent::from_int(20), kernel::Rounding::Kopeck)
                .vat()
        } else {
            Amount::ZERO
        }
    };
    let mut dues = Vec::new();
    for c in customers {
        // The nonresidents (currency) and the prepaying customers owe nothing on the opening date.
        if c.kind == CustomerKind::Nonresident
            || c.pay_profile == PayProfile::Prepay
            || !rng.chance(profile.debtors)
        {
            continue;
        }
        let amount = rng.amount(uah(profile.debt.0), uah(profile.debt.1), uah(10));
        let vat = vat_of(amount, org.vat_payer);
        demo.push(
            vol::OPENING_SETTLEMENTS,
            debt_row(
                Ref::new(c.cp),
                Ref::new(c.contract),
                OpeningSide::Customer,
                amount,
                vat,
            )
            .into_value(),
        )?;
        let due = opening + chrono::Duration::days(rng.range(3, i64::from(c.pay_days.max(5))));
        dues.push(OpeningDue {
            side: DueSide::Customer,
            cp: c.cp,
            contract: c.contract,
            amount,
            due,
            profile: Some(c.pay_profile),
        });
    }
    for s in suppliers {
        if s.currency.is_some() || !rng.chance(profile.creditors) {
            continue;
        }
        let amount = rng.amount(uah(profile.debt.0), uah(profile.debt.1), uah(10));
        let card = demo.ctx.catalog_item_of(Counterparty::CODE, &s.cp)?;
        let payer = card
            .data
            .read(CounterpartyData::F.vat_payer)?
            // saturate: a card without the sign of a VAT payer is not one (the default of the field)
            .unwrap_or(false);
        let vat = vat_of(amount, org.vat_payer && payer);
        demo.push(
            vol::OPENING_SETTLEMENTS,
            debt_row(
                Ref::new(s.cp),
                Ref::new(s.contract),
                OpeningSide::Supplier,
                amount,
                vat,
            )
            .into_value(),
        )?;
        let due = opening + chrono::Duration::days(rng.range(3, i64::from(s.pay_days.max(5))));
        dues.push(OpeningDue {
            side: DueSide::Supplier,
            cp: s.cp,
            contract: s.contract,
            amount,
            due,
            profile: None,
        });
    }
    demo.put(OPENING_DUES, dues)
}

/// A money row of the opening document: money on a bank account.
fn money_row(account: Id, amount: Amount) -> Body {
    let c = CashLine::F;
    Body::new()
        .set(c.kind, CashKind::Bank)
        .set(c.bank_account, Ref::new(account))
        .set(c.amount, amount)
}

/// A settlement row of the opening document.
fn debt_row(
    cp: Ref<Counterparty>,
    contract: Ref<Contract>,
    side: OpeningSide,
    amount: Amount,
    vat: Amount,
) -> Body {
    let s = SettlementLine::F;
    Body::new()
        .set(s.counterparty, cp)
        .set(s.contract, contract)
        .set(s.side, side)
        .set(s.amount, amount)
        .set(s.vat_amount, vat)
}

/// An opening debt waiting for the opening document (the session value [`OPENING_DUES`]): a
/// customer's with its pay profile, a supplier's without.
#[derive(serde::Serialize, serde::Deserialize)]
struct OpeningDue {
    side: DueSide,
    cp: Id,
    contract: Id,
    amount: Amount,
    due: NaiveDate,
    #[serde(skip_serializing_if = "Option::is_none")]
    profile: Option<PayProfile>,
}

/// The side of an opening debt.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum DueSide {
    Customer,
    Supplier,
}

/// Appends the volume rows to the tables of the story's opening document (`opening.stock`,
/// `opening.cash`, `opening.settlements`) and balances them through `equity` (441; the proprietor's
/// capital 401 for a sole proprietor); with volume off, the tables stay as they are. Rows that
/// another module adds to `opening.accounts` for the volume objects (the payroll of the month
/// before the start) are balanced by that module.
pub fn append_opening(
    demo: &Demo<'_, '_>,
    tables: &mut Value,
    equity: engine::typed::Account,
) -> Result<()> {
    if !demo.volume().is_on() {
        return Ok(());
    }
    // Only the appended rows are balanced: the story's document does not balance on its own (its
    // equity covers the fixed assets in the assets module's separate opening document).
    let mut appended = Value::Object(serde_json::Map::new());
    for (key, table) in [
        (vol::OPENING_STOCK, "stock"),
        (vol::OPENING_CASH, "cash"),
        (vol::OPENING_SETTLEMENTS, "settlements"),
    ] {
        let rows = demo.list(key);
        if rows.is_empty() {
            continue;
        }
        appended[table] = Value::Array(rows.clone());
        match tables.get_mut(table).and_then(Value::as_array_mut) {
            Some(existing) => existing.extend(rows),
            None => tables[table] = Value::Array(rows),
        }
    }
    let imbalance = opening_imbalance(&appended)?;
    if !imbalance.is_zero() {
        let a = AccountLine::F;
        let row = Body::new().set(a.account, equity);
        let row = if imbalance.is_positive() {
            row.set(a.cr, imbalance.abs())
        } else {
            row.set(a.dr, imbalance.abs())
        }
        .into_value();
        match tables.get_mut("accounts").and_then(Value::as_array_mut) {
            Some(rows) => rows.push(row),
            None => tables["accounts"] = json!([row]),
        }
    }
    Ok(())
}

/// The balance of account 00 the opening document would leave (debit positive): the rows of the
/// accounts (but class 0, off the balance), the stock, the money, the debts.
fn opening_imbalance(tables: &Value) -> Result<Amount> {
    let amount = |row: &Value, key: &str| -> Result<Amount> {
        engine::demo::amount_of(row, key).or_else(|_| match row.get(key) {
            Some(Value::Number(n)) => n
                .to_string()
                .parse()
                .map_err(|_| Error::internal(format!("некоректна сума {n}"))),
            _ => Ok(Amount::ZERO),
        })
    };
    let rows = |table: &str| -> Vec<Value> {
        tables
            .get(table)
            .and_then(Value::as_array)
            .cloned()
            // saturate: demo database: the generator's own value, not an accounting fact
            .unwrap_or_default()
    };
    let mut total = Amount::ZERO;
    for row in rows("accounts") {
        if row["account"].as_str().is_some_and(|a| a.starts_with('0')) {
            continue;
        }
        total += amount(&row, "dr")?;
        total -= amount(&row, "cr")?;
    }
    for row in rows("stock").iter().chain(rows("cash").iter()) {
        total += amount(row, "amount")?;
    }
    for row in rows("settlements") {
        let a = amount(&row, "amount")?;
        total = if row["side"] == "SUPPLIER" {
            total - a
        } else {
            total + a
        };
    }
    Ok(total)
}

/// After the opening document is posted: the opening debts published as [`Receivable`] and
/// [`Payable`] of that document (see the module documentation).
pub fn publish_opening_dues(demo: &mut Demo<'_, '_>, opening: &Value) -> Result<()> {
    let Some(dues) = demo.take(OPENING_DUES) else {
        return Ok(());
    };
    let doc = id_of(opening)?;
    let dues: Vec<OpeningDue> = serde_json::from_value(dues)
        .map_err(|e| Error::internal(format!("борги на початок: {e}")))?;
    for d in dues {
        match (d.side, d.profile) {
            (DueSide::Customer, Some(profile)) => demo.vol_push(&Receivable {
                doc,
                cp: d.cp,
                contract: d.contract,
                amount: d.amount,
                due: d.due,
                profile,
            })?,
            (DueSide::Customer, None) => {
                return Err(Error::internal(
                    "борг покупця на початок без профілю оплати",
                ));
            }
            (DueSide::Supplier, _) => demo.vol_push(&Payable {
                doc,
                cp: d.cp,
                contract: d.contract,
                amount: d.amount,
                due: d.due,
            })?,
        }
    }
    Ok(())
}

// ---- the organization card -----------------------------------------------------------------

/// The size of a template's organization in a volume mode: the category of ст. 2 ч. 2 Закону
/// № 996-XIV, the set of statements and the number of employees on labour contracts.
pub struct Size {
    pub category: engine::core_catalogs::EnterpriseCategory,
    pub framework: engine::core_catalogs::ReportingFramework,
    pub employees: u32,
}

/// Puts `size` on the data of the organization card (a key the card has keeps its place).
pub fn sized(data: Body, size: &Size) -> Body {
    let f = engine::core_catalogs::OrganizationData::F;
    data.set(f.enterprise_category, size.category)
        .set(f.reporting_framework, size.framework)
        .set(f.employees, i64::from(size.employees))
}

// ---- policy and rates across the years -----------------------------------------------------

/// The months of a volume database's calendar, from its start to the month of the cutoff.
pub fn calendar_months(demo: &Demo<'_, '_>) -> Vec<Period> {
    let plan = demo.plan();
    let mut out = Vec::new();
    let mut p = plan.start;
    while p <= plan.through.period() {
        out.push(p);
        p = p.next();
    }
    out
}

/// Records that the rates are seeded up to the last date of the seeding (the setup of a volume
/// database calls it after `seed_rates`).
pub fn rates_seeded(demo: &mut Demo<'_, '_>) -> Result<()> {
    let through = demo.last_date();
    demo.put(RATES_THROUGH, through)
}

/// The last date the rates are seeded to.
fn rates_through(demo: &Demo<'_, '_>) -> Option<NaiveDate> {
    demo.get(RATES_THROUGH)
        // saturate: demo database: the generator's own value, not an accounting fact
        .and_then(|v| serde_json::from_value(v.clone()).ok())
}

/// A currency's rate points in a month: each is (day, rate), the day from which the rate holds.
pub type RatePoints = fn(Period) -> Result<Vec<(NaiveDate, Rate)>>;

/// The Day part of the multi-year rates: on the first running day after the rates seeded with the
/// database (a later `demo.extend`), sets the rates for the rest of that month from the month's
/// points given by `points`: every working day gets the rate of the last point (as in
/// `seed_rates`). Call [`rates_month_done`] after all currencies of the template.
pub fn rates_of_month(demo: &mut Demo<'_, '_>, currency: &str, points: RatePoints) -> Result<()> {
    let today = demo.today_of_run();
    if rates_through(demo).is_some_and(|t| t >= today) {
        return Ok(());
    }
    let period = Period::of(today);
    let pts = points(period)?;
    for day in today.iter_days().take_while(|d| *d <= period.last_day()) {
        let at = pts.iter().rfind(|(d, _)| *d <= day).or(pts.first());
        if let Some((point, rate)) = at
            && (*point == day || kernel::dates::is_weekday(day))
        {
            demo.call(
                "rates.set",
                crate::rpc::rates_set(currency, day, &rate.to_string())?,
            )?;
        }
    }
    Ok(())
}

/// Marks the rates as seeded to the end of the running month (call it after [`rates_of_month`] for
/// every currency of the template).
pub fn rates_month_done(demo: &mut Demo<'_, '_>) -> Result<()> {
    let today = demo.today_of_run();
    if rates_through(demo).is_some_and(|t| t >= today) {
        return Ok(());
    }
    demo.put(RATES_THROUGH, Period::of(today).last_day())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_weights_are_zipf_like() {
        let all: u64 = (0..300).map(|r| u64::from(zipf(r))).sum();
        let top: u64 = (0..20).map(|r| u64::from(zipf(r))).sum();
        // About half of the sales to the first 20 of 300 customers.
        assert!(
            top * 100 / all >= 40 && top * 100 / all <= 55,
            "{top} / {all}"
        );
    }

    #[test]
    fn the_imbalance_of_the_opening_counts_every_table() {
        let tables = json!({
            "accounts": [{"account": "401", "cr": "100"}, {"account": "023", "dr": "5"}],
            "stock": [{"amount": "60"}],
            "cash": [{"amount": "70"}],
            "settlements": [{"side": "CUSTOMER", "amount": "20"},
                            {"side": "SUPPLIER", "amount": "30"}],
        });
        assert_eq!(opening_imbalance(&tables).unwrap(), uah(20));
    }

    #[test]
    fn every_profile_is_consistent() {
        for p in [
            &trade::PROFILE,
            &retail::PROFILE,
            &production::PROFILE,
            &fop3::PROFILE,
            &it_diia::PROFILE,
        ] {
            let mut names = std::collections::BTreeSet::new();
            for g in p.groups {
                for product in g.products {
                    let packs = product.variants(g);
                    // The items are drawn by the number of the packs of the group.
                    assert_eq!(packs.len(), g.variants.len(), "{}", product.name);
                    for (n, v) in packs.iter().enumerate() {
                        let name = product.name(v);
                        assert!(names.insert(name.clone()), "{}: {name}", p.template);
                        let code = product.code(n);
                        assert!(
                            code.len() == 10 && code.bytes().all(|b| b.is_ascii_digit()),
                            "{name}: {code}"
                        );
                    }
                }
            }
            let possible = names.len() as u32;
            assert!(
                possible >= p.items,
                "{}: {possible} < {}",
                p.template,
                p.items
            );
            for s in p.services {
                assert!(
                    names.insert(s.name.to_string()),
                    "{}: {}",
                    p.template,
                    s.name
                );
            }
            let mut codes = std::collections::BTreeSet::new();
            for d in p.divisions {
                for pos in d.positions {
                    assert!(pos.pay.0 <= pos.pay.1, "{}", pos.code);
                    assert!(pos.female <= 1000);
                    // One card per code: the same position in two divisions shares it.
                    codes.insert(pos.code);
                }
            }
            assert!(!codes.is_empty(), "{}", p.template);
        }
    }
}
