//! The module's sample documents for the print samples (`ledgerd print-samples`, the server test
//! `every_print_form_prints_on_the_demo_year`), because the demo year has no assessed doubtful
//! receivable and no long-term loan. In December of the demo year the builder posts the year-end
//! assessment of the largest customer debt on 361 and the repayment schedule of a loan from a
//! fictional bank («(зразок)»). Every call goes through the RPC methods the clients use
//! (`catalog.save`, `doc.save`), and the bodies are written from their structures. The server runs
//! the builder in a savepoint that it rolls back, so the demo database is never changed.

use std::collections::BTreeMap;

use engine::acc;
use engine::core_catalogs::{
    CONTRACT_KIND_OTHER, CashFlowActivity, ContractData, CounterpartyData, CounterpartyKind,
};
use engine::kinds::{Contract, Counterparty};
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref};
use rust_decimal_macros::dec;
use serde::Serialize;

use crate::documents::bad_debt_writeoff::{
    BAD_DEBT_WRITEOFF, BadDebtSign, WriteoffHeader, WriteoffRow, WriteoffSource, WriteoffTables,
};
use crate::documents::doubtful_debt_assessment::{
    AssessmentHeader, AssessmentTables, DOUBTFUL_ASSESSMENT, DebtRow,
};
use crate::documents::loan_schedule::{LOAN_SCHEDULE, PaymentRow, ScheduleHeader, ScheduleTables};
use crate::documents::service_wip_count::{
    SERVICE_WIP_COUNT, ServiceWipHeader, ServiceWipRow, ServiceWipTables,
};

/// Registers the builders, one per document type. Each runs on its own in the savepoint of the
/// samples, in the order of the forms that need it.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<print::samples::Samples>(print::samples::sample(
        &[DOUBTFUL_ASSESSMENT],
        |ctx, org, year| {
            Ok(BTreeMap::from([(
                DOUBTFUL_ASSESSMENT,
                doubtful_debt_assessment(ctx, org, year)?,
            )]))
        },
    ));
    m.contribute::<print::samples::Samples>(print::samples::sample(
        &[BAD_DEBT_WRITEOFF],
        |ctx, org, year| {
            Ok(BTreeMap::from([(
                BAD_DEBT_WRITEOFF,
                bad_debt_writeoff(ctx, org, year)?,
            )]))
        },
    ));
    m.contribute::<print::samples::Samples>(print::samples::sample(
        &[SERVICE_WIP_COUNT],
        |ctx, org, year| {
            Ok(BTreeMap::from([(
                SERVICE_WIP_COUNT,
                service_wip_count(ctx, org, year)?,
            )]))
        },
    ));
    m.contribute::<print::samples::Samples>(print::samples::sample(
        &[LOAN_SCHEDULE],
        |ctx, org, year| {
            Ok(BTreeMap::from([(
                LOAN_SCHEDULE,
                loan_schedule(ctx, org, year)?,
            )]))
        },
    ));
}

/// The params of `catalog.save`: a new card.
#[derive(Serialize)]
struct CatalogSave<'a> {
    #[serde(rename = "type")]
    catalog_type: &'a str,
    item: NewItem<'a>,
}

/// The card of [`CatalogSave`]: its name and data.
#[derive(Serialize)]
struct NewItem<'a> {
    name: &'a str,
    data: Value,
}

/// The params of `doc.save`: the document, posted.
#[derive(Serialize)]
struct DocSave<'a> {
    doc: NewDoc<'a>,
    post: bool,
}

/// The document of [`DocSave`].
#[derive(Serialize)]
struct NewDoc<'a> {
    #[serde(rename = "type")]
    doc_type: &'a str,
    org: Id,
    date: Date,
    header: Value,
    tables: Value,
}

/// The commission of a sample act: up to three employee records of `org` working on
/// `on`, the first chairs (`engine::people::working_commission`); none without the records.
fn commission(ctx: &WriteCtx<'_>, org: Id, on: Date) -> Result<Vec<Body>> {
    let f = engine::people::CommissionMember::F;
    Ok(
        engine::people::working_commission(&ctx.read(), &org, &[], None, on, 3)?
            .into_iter()
            .map(|m| {
                Body::new()
                    .set(f.employee, m.employee)
                    .set(f.chairman, m.chairman)
            })
            .collect(),
    )
}

fn date(year: i32, month: u32, day: u32) -> Result<Date> {
    Date::from_ymd_opt(year, month, day).ok_or_else(|| Error::internal("зразок: некоректна дата"))
}

fn id_of(v: &Value) -> Result<Id> {
    let id = v["id"]
        .as_str()
        .ok_or_else(|| Error::internal("зразок: метод не повернув id"))?;
    Id::parse(id).map_err(|_| Error::internal("зразок: метод не повернув id"))
}

/// Creates a card of the catalog `K` (`catalog.save`); returns its id.
fn card<K: Kind>(ctx: &mut WriteCtx<'_>, name: &str, data: Body) -> Result<Id> {
    let params = CatalogSave {
        catalog_type: K::CODE,
        item: NewItem {
            name,
            data: data.into(),
        },
    };
    id_of(&ctx.call_method("catalog.save", serde_json::to_value(params)?)?)
}

/// Posts a new document (`doc.save {post: true}`); returns its id.
fn post(
    ctx: &mut WriteCtx<'_>,
    doc_type: &str,
    org: Id,
    date: Date,
    header: Body,
    tables: Body,
) -> Result<Id> {
    save(ctx, doc_type, org, date, header, tables, true)
}

/// Saves the sample, posted when `post`.
fn save(
    ctx: &mut WriteCtx<'_>,
    doc_type: &str,
    org: Id,
    date: Date,
    header: Body,
    tables: Body,
    post: bool,
) -> Result<Id> {
    let doc = NewDoc {
        doc_type,
        org,
        date,
        header: header.into(),
        tables: tables.into(),
    };
    let params = serde_json::to_value(DocSave { doc, post })?;
    id_of(&ctx.call_method("doc.save", params)?)
}

/// The largest debt of a customer on 361 on `on`: (account, counterparty, contract, amount).
fn largest_debt(
    ctx: &mut WriteCtx<'_>,
    org: Id,
    on: Date,
) -> Result<(String, Id, Option<Id>, Amount)> {
    let rows = ctx.read().account_balance(
        &org,
        &AccountQuery::new(acc::DOMESTIC_CUSTOMERS.code()).by_subconto(2),
        MomentBound::end_of_day(on),
    )?;
    let Some(debt) = rows
        .iter()
        .filter(|r| r.net().is_positive() && r.sub[0].is_some())
        .max_by_key(|r| r.net())
    else {
        return Err(Error::business(
            "у демо-даних на 31.12 немає дебіторської заборгованості на 361",
        ));
    };
    let [Some(counterparty), contract, _] = &debt.sub else {
        return Err(Error::internal("зразок: борг без контрагента"));
    };
    let counterparty = Id::parse(counterparty)
        .map_err(|_| Error::internal("зразок: некоректний контрагент боргу"))?;
    let contract = contract
        .as_deref()
        .map(Id::parse)
        .transpose()
        .map_err(|_| Error::internal("зразок: некоректний договір боргу"))?;
    Ok((debt.account.clone(), counterparty, contract, debt.net()))
}

/// The write-off of a bad debt: a tenth of the largest debt of a customer on 361, to the expenses,
/// the limitation period passed (НП(С)БО 10 п. 11; ПКУ пп. 14.1.11 «а»).
fn bad_debt_writeoff(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<Id> {
    let on = date(year, 12, 31)?;
    let (account, counterparty, contract, debt) = largest_debt(ctx, org, on)?;
    let h = WriteoffHeader::F;
    let header = Body::new().set(
        h.basis,
        "Акт інвентаризації розрахунків; претензія з датою (минув строк позовної давності)"
            .to_string(),
    );
    let r = WriteoffRow::F;
    let row = Body::new()
        .set(
            r.account,
            engine::typed::Account::parse(&account, &ctx.read().chart()?)?,
        )
        .set(r.counterparty, Ref::new(counterparty))
        .set_or_null(r.contract, contract.map(Ref::new))
        .set(r.amount, debt.mul_dec(dec!(0.1)))
        .set(r.writeoff_source, WriteoffSource::Expense)
        .set(r.bad_debt_sign, BadDebtSign::A)
        .set(
            r.evidence,
            "Претензія від 10.02.2023 без відповіді".to_string(),
        );
    let tables = Body::new()
        .table(WriteoffTables::F.debts, [row])
        .table(WriteoffTables::F.commission, commission(ctx, org, on)?);
    post(ctx, BAD_DEBT_WRITEOFF, org, on, header, tables)
}

/// The year-end assessment of a doubtful receivable: half of the largest debt of a customer on
/// 361 (П(С)БО 10 п. 8).
fn doubtful_debt_assessment(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<Id> {
    let on = date(year, 12, 31)?;
    let rows = ctx.read().account_balance(
        &org,
        &AccountQuery::new(acc::DOMESTIC_CUSTOMERS.code()).by_subconto(2),
        MomentBound::end_of_day(on),
    )?;
    let Some(debt) = rows
        .iter()
        .filter(|r| r.net().is_positive() && r.sub[0].is_some())
        .max_by_key(|r| r.net())
    else {
        return Err(Error::business(
            "у демо-даних на 31.12 немає дебіторської заборгованості на 361",
        ));
    };
    let [Some(counterparty), contract, _] = &debt.sub else {
        return Err(Error::internal("зразок: борг без контрагента"));
    };
    let counterparty = Id::parse(counterparty)
        .map_err(|_| Error::internal("зразок: некоректний контрагент боргу"))?;
    let contract = contract
        .as_deref()
        .map(Id::parse)
        .transpose()
        .map_err(|_| Error::internal("зразок: некоректний договір боргу"))?;
    let half = debt.net().mul_dec(dec!(0.5));
    let h = AssessmentHeader::F;
    let header = Body::new().set(h.basis, "Наказ про інвентаризацію розрахунків".to_string());
    let r = DebtRow::F;
    let row = Body::new()
        .set(
            r.account,
            engine::typed::Account::parse(&debt.account, &ctx.read().chart()?)?,
        )
        .set(r.counterparty, Ref::new(counterparty))
        .set_or_null(r.contract, contract.map(Ref::new))
        .set(r.amount, half)
        .set(r.reason, "Прострочення понад 180 днів".to_string());
    let tables = Body::new()
        .table(AssessmentTables::F.debts, [row])
        .table(AssessmentTables::F.commission, commission(ctx, org, on)?);
    post(ctx, DOUBTFUL_ASSESSMENT, org, on, header, tables)
}

/// A repayment schedule of a long-term bank loan (НП(С)БО 2 п. 2: the part due within 12
/// months is reclassified to current liabilities).
fn loan_schedule(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<Id> {
    let c = CounterpartyData::F;
    let bank = card::<Counterparty>(
        ctx,
        "АТ «Банк-кредитор» (зразок)",
        Body::new()
            .set(c.kind, CounterpartyKind::Legal)
            .set(c.edrpou, "14360570".to_string()),
    )?;
    let k = ContractData::F;
    let contract = card::<Contract>(
        ctx,
        "Кредитний договір № К-1 (зразок)",
        Body::new()
            .set(k.org, Ref::new(org))
            .set(k.counterparty, Ref::new(bank))
            .set(k.kind, CONTRACT_KIND_OTHER.to_string())
            .set(k.number, "К-1".to_string())
            .set(k.date, date(year, 12, 1)?)
            .set(k.activity, CashFlowActivity::Financing),
    )?;
    let h = ScheduleHeader::F;
    let header = Body::new()
        .set(h.account, acc::LONG_TERM_BANK_LOANS_UAH.account())
        .set(h.counterparty, Ref::new(bank))
        .set(h.contract, Ref::new(contract));
    let p = PaymentRow::F;
    let payment = |due: Date| {
        Body::new()
            .set(p.due_date, due)
            .text(p.amount, Amount::from_int(40_000))
    };
    let payments = [
        payment(date(year + 1, 6, 30)?),
        payment(date(year + 1, 12, 31)?),
        payment(date(year + 2, 6, 30)?),
    ];
    let tables = Body::new().table(ScheduleTables::F.payments, payments);
    post(ctx, LOAN_SCHEDULE, org, date(year, 12, 15)?, header, tables)
}

/// The count of services' work in progress on 31 December: the «без об'єкта» pool with nothing left
/// on 23 (0,00, which is valid on any demo database, whatever its 23 holds).
fn service_wip_count(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<Id> {
    let on = date(year, 12, 31)?;
    let h = ServiceWipHeader::F;
    let header = Body::new()
        .set(h.order_number, "15-І".to_string())
        .set(h.order_date, date(year, 12, 20)?);
    let r = ServiceWipRow::F;
    let row = Body::new()
        .set(r.work_state, "Незданих робіт немає (зразок)".to_string())
        .set(r.wip_amount, Amount::ZERO);
    let tables = Body::new()
        .table(ServiceWipTables::F.wip_services, [row])
        .table(ServiceWipTables::F.commission, commission(ctx, org, on)?);
    // Where the production module keeps 23 (the demo database, by its data), the count is not
    // posted (its posting is rejected), so the sample prints a saved one.
    let posted = !crate::closing::overhead_distributed_elsewhere(&ctx.read(), &org, on)?;
    save(ctx, SERVICE_WIP_COUNT, org, on, header, tables, posted)
}
