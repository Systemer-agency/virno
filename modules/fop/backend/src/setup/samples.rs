//! Sample declarations for the print samples (`ledgerd print-samples`).
//!
//! The demo year is a limited liability company on the general system, so it has neither of the
//! declaration documents of the module. The builder creates two small payers in a savepoint that
//! the server rolls back:
//!
//! * «ФОП … (зразок)»: 3 група, 5 %, КВЕД 62.01, one receipt from a customer, the annual
//!   declaration F0103309 (`fop.declaration`);
//! * «ТОВ … (зразок)»: юрособа 3 групи, 5 %, one receipt, the declaration J0103509 for the fourth
//!   quarter (`fop.single_tax_legal_declaration`).
//!
//! Every call goes through the same RPC methods the clients use (`catalog.save`, `doc.new`,
//! `doc.save`); the cards are written through their typed structures. The names and codes are
//! fictional.

use std::collections::BTreeMap;

use engine::cash::{BankAccountData, BankAccountKind};
use engine::core_catalogs::{
    CONTRACT_KIND_SALE, ContractData, CounterpartyData, CounterpartyKind, OrgKind, OrgTaxSystem,
    OrganizationData,
};
use engine::kinds::{BankAccount, Contract, Counterparty, Organization};
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref};
use serde::Serialize;

use crate::documents::{FOP_DECLARATION, LEGAL_DECLARATION};

/// Document types the builder covers.
pub const TYPES: &[&str] = &[FOP_DECLARATION, LEGAL_DECLARATION];

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<print::samples::Samples>(print::samples::sample(
        TYPES,
        |ctx, _demo_org, year| build(ctx, year),
    ));
}

fn id_of(v: &Value) -> Result<Id> {
    v["id"]
        .as_str()
        // saturate(own_value): demo database: the id in the server's own answer; a missing id is
        // reported just below (ok_or_else)
        .and_then(|s| Id::parse(s).ok())
        .ok_or_else(|| Error::internal("зразок декларації: метод не повернув id"))
}

/// The parameters of `catalog.save`: a new item.
#[derive(Serialize)]
struct CatalogSave<'a> {
    #[serde(rename = "type")]
    catalog_type: &'a str,
    item: NewItem<'a>,
}

/// A new item of `catalog.save`: its name and data.
#[derive(Serialize)]
struct NewItem<'a> {
    name: &'a str,
    data: Value,
}

/// The parameters of `doc.new`.
#[derive(Serialize)]
struct DocNew<'a> {
    #[serde(rename = "type")]
    doc_type: &'a str,
    org: Id,
    date: &'a str,
}

/// The parameters of `doc.save`.
#[derive(Serialize)]
struct DocSave {
    doc: Value,
    post: bool,
}

/// The parameters of `catalog.list`: a search by text.
#[derive(Serialize)]
struct CatalogSearch<'a> {
    #[serde(rename = "type")]
    catalog_type: &'a str,
    search: &'a str,
    limit: i64,
}

/// A new card of the catalog `K` (`catalog.save`).
fn save_item<K: Kind>(ctx: &mut WriteCtx<'_>, name: &str, data: Body) -> Result<Id> {
    let params = CatalogSave {
        catalog_type: K::CODE,
        item: NewItem {
            name,
            data: data.into(),
        },
    };
    let v = ctx.call_method("catalog.save", serde_json::to_value(params)?)?;
    id_of(&v)
}

/// A posted document: `doc.new`, header and tables, `doc.save {post: true}`.
fn post(
    ctx: &mut WriteCtx<'_>,
    ty: &str,
    org: Id,
    date: &str,
    header: Value,
    tables: Value,
) -> Result<Id> {
    let params = DocNew {
        doc_type: ty,
        org,
        date,
    };
    let mut doc = ctx.call_method("doc.new", serde_json::to_value(params)?)?;
    // saturate: demo database: the generator's own value, not an accounting fact
    for (k, v) in header.as_object().cloned().unwrap_or_default() {
        doc["header"][k] = v;
    }
    // saturate: demo database: the generator's own value, not an accounting fact
    for (k, v) in tables.as_object().cloned().unwrap_or_default() {
        doc["tables"][k] = v;
    }
    let saved = ctx.call_method(
        "doc.save",
        serde_json::to_value(DocSave { doc, post: true })?,
    )?;
    id_of(&saved)
}

/// The КВЕД catalog item by its code.
fn kved(ctx: &mut WriteCtx<'_>, code: &str) -> Result<Id> {
    let params = CatalogSearch {
        catalog_type: engine::core_catalogs::KVED,
        search: code,
        limit: 50,
    };
    let list = ctx.call_method("catalog.list", serde_json::to_value(params)?)?;
    let found = list["items"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|i| i["code"].as_str() == Some(code))
        .ok_or_else(|| Error::business(format!("у довіднику КВЕД немає коду {code}")))?;
    id_of(found)
}

/// A sample payer: name, organization data, IBAN of its account, ЄДРПОУ of its customer and
/// the amount received.
struct Sample<'a> {
    name: &'a str,
    data: Body,
    iban: &'a str,
    customer: &'a str,
    amount: i64,
}

/// A payer with a status from 1 January, a bank account and one receipt from a customer.
fn payer(ctx: &mut WriteCtx<'_>, year: i32, s: Sample<'_>) -> Result<Id> {
    let Sample {
        name,
        data,
        iban,
        customer,
        amount,
    } = s;
    let org = save_item::<Organization>(ctx, name, data)?;
    let it = kved(ctx, "62.01")?;
    let status = crate::setup::status_body(engine::typed::Ref::new(it));
    post(
        ctx,
        crate::documents::TAX_STATUS,
        org,
        &format!("{year}-01-01"),
        status.0,
        status.1,
    )?;
    let b = BankAccountData::F;
    let bank = save_item::<BankAccount>(
        ctx,
        "Поточний рахунок (зразок)",
        Body::new()
            .org(org)
            .set(b.iban, iban.to_string())
            .set(b.bank_name, "АТ «Демо Банк»".to_string())
            .set(b.kind, BankAccountKind::Current),
    )?;
    let c = CounterpartyData::F;
    let customer = save_item::<Counterparty>(
        ctx,
        "ТОВ «Замовник» (зразок)",
        Body::new()
            .set(c.kind, CounterpartyKind::Legal)
            .set(c.edrpou, customer.to_string()),
    )?;
    let k = ContractData::F;
    let contract = save_item::<Contract>(
        ctx,
        "Договір надання послуг (зразок)",
        Body::new()
            .set(k.org, Ref::new(org))
            .set(k.counterparty, Ref::new(customer))
            .set(k.kind, CONTRACT_KIND_SALE.to_string()),
    )?;
    // The year's customer payment goes through the bank receipt of the cash module (found by
    // capability).
    let receipt = ctx
        .app()
        .documents_with(Cap::MoneyReceipt(engine::cash::HolderKind::Bank))
        .into_iter()
        .next()
        .ok_or_else(|| Error::business("Зразки ФОП потребують модуля «Банк і каса»"))?;
    post(
        ctx,
        &receipt,
        org,
        &format!("{year}-12-10"),
        // `json!`, not a structure: the bank receipt is a document of the cash module, found by
        // its capability (a module does not see the structures of another)
        json!({"bankAccount": bank.to_string(), "operation": "CUSTOMER_PAYMENT",
               "counterparty": customer.to_string(), "contract": contract.to_string(),
               "amount": amount}),
        Body::new().into(),
    )?;
    Ok(org)
}

/// The header of the annual declaration of `year`.
fn annual_header(year: i32) -> Value {
    use crate::documents::fop_declaration::DeclarationHeader;
    use crate::domain::decl_period::DeclPeriod;
    let f = DeclarationHeader::F;
    Body::new()
        .set(f.year, i64::from(year))
        .set(f.period_type, DeclPeriod::Year)
        .into()
}

/// The card of a sample payer on the 3rd group of the single tax, not a VAT payer: its kind and
/// code, then `name` stored in `name_field` (the full name of a ФОП, the director of a company).
fn payer_card(
    kind: OrgKind,
    edrpou: &str,
    name_field: engine::typed::FieldId<String, impl Sized>,
    name: &str,
) -> Body {
    let f = OrganizationData::F;
    Body::new()
        .set(f.kind, kind)
        .set(f.edrpou, edrpou.to_string())
        .set(f.ipn, String::new())
        .set(f.tax_system, OrgTaxSystem::Single3)
        .set(f.vat_payer, false)
        .set(name_field, name.to_string())
}

/// Builds and posts one declaration of each type; returns them by type.
pub fn build(ctx: &mut WriteCtx<'_>, year: i32) -> Result<BTreeMap<String, Id>> {
    let fop = payer(
        ctx,
        year,
        Sample {
            name: "ФОП Зразкова Олена Петрівна (зразок)",
            data: payer_card(
                OrgKind::Fop,
                "3111111111",
                OrganizationData::F.full_name,
                "Зразкова Олена Петрівна",
            ),
            iban: "UA713000010000026009000000901",
            customer: "41000007",
            amount: 120_000,
        },
    )?;
    let fop_decl = post(
        ctx,
        FOP_DECLARATION,
        fop,
        &format!("{year}-12-31"),
        annual_header(year),
        Body::new().into(),
    )?;
    let legal = payer(
        ctx,
        year,
        Sample {
            name: "ТОВ «Зразок Єдиний» (зразок)",
            data: payer_card(
                OrgKind::Legal,
                "30000015",
                OrganizationData::F.director,
                "Директоренко Петро Іванович",
            ),
            iban: "UA443000010000026009000000902",
            customer: "42000008",
            amount: 250_000,
        },
    )?;
    let legal_decl = post(
        ctx,
        LEGAL_DECLARATION,
        legal,
        &format!("{year}-12-31"),
        annual_header(year),
        Body::new().into(),
    )?;
    Ok(BTreeMap::from([
        (FOP_DECLARATION.to_string(), fop_decl),
        (LEGAL_DECLARATION.to_string(), legal_decl),
    ]))
}
