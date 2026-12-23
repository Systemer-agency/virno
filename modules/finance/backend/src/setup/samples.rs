//! The module's sample documents for the print samples (`ledgerd print-samples`, the server test
//! `every_print_form_prints_on_the_demo_year`). The demo year has no financial contracts, so the
//! builder adds, in December of the demo year, a finance lease of a truck (fictional lessor,
//! «(зразок)»), recognizes it and posts its schedule of payments, and also an accrual of dividends
//! to two fictional participants. The server runs the builder in a savepoint it rolls back, so the
//! demo database is never changed.

use engine::acc;
use std::collections::BTreeMap;

use engine::core_catalogs::{
    CONTRACT_KIND_OTHER, CashFlowActivity, ContractData, CounterpartyData, CounterpartyKind,
};
use engine::kinds::{Contract, Counterparty};
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref};
use kernel::{CurAmount, Percent};
use serde::Serialize;

use crate::documents::dividends_accrual::{DividendsHeader, DividendsTables, ParticipantRow};
use crate::documents::finance_schedule::{SCHEDULE_DOC, ScheduleHeader};
use crate::documents::lease_recognition::{RECOGNITION, RecognitionHeader};
use crate::domain::dates::PayDay;
use crate::domain::interest::InterestMethod;
use crate::extensions::contract::ContractTerms;
use crate::model::fin_kind::FinKind;
use crate::queries::dividends::DIVIDENDS_DOC;

/// Document types the builder covers.
pub const TYPES: &[&str] = &[SCHEDULE_DOC, RECOGNITION, DIVIDENDS_DOC];

/// The params of `doc.save` (the RPC method the clients call): the document, posted.
#[derive(Serialize)]
struct DocSave<'a> {
    doc: Doc<'a>,
    post: bool,
}

/// The document of [`DocSave`].
#[derive(Serialize)]
struct Doc<'a> {
    #[serde(rename = "type")]
    doc_type: &'a str,
    org: Id,
    date: Date,
    header: Value,
    tables: Value,
}

fn post(ctx: &mut WriteCtx<'_>, ty: &str, org: Id, date: Date, header: Body) -> Result<Id> {
    post_with(ctx, ty, org, date, header, Body::new())
}

fn post_with(
    ctx: &mut WriteCtx<'_>,
    ty: &str,
    org: Id,
    date: Date,
    header: Body,
    tables: Body,
) -> Result<Id> {
    let params = DocSave {
        doc: Doc {
            doc_type: ty,
            org,
            date,
            header: header.into(),
            tables: tables.into(),
        },
        post: true,
    };
    let saved = ctx.call_method("doc.save", serde_json::to_value(params)?)?;
    saved["id"]
        .as_str()
        // saturate(own_value): demo database: the id in the server's own answer; a missing id is
        // reported just below (ok_or_else)
        .and_then(|s| Id::parse(s).ok())
        .ok_or_else(|| Error::internal("зразок фінансових договорів: немає id"))
}

/// Lays `data` over the default values declared by the fields of `catalog_type` (those of other
/// modules' extensions too), as the form of a new card does.
fn with_card_defaults(ctx: &WriteCtx<'_>, catalog_type: &str, data: Value) -> Value {
    let mut row = engine::Row::new();
    for f in ctx
        .app()
        .catalog_meta(catalog_type)
        .into_iter()
        .flat_map(|m| &m.fields)
    {
        if let Some(d) = &f.default {
            row.insert(f.name.clone(), d.clone());
        }
    }
    if let Value::Object(given) = data {
        row.extend(given);
    }
    Value::Object(row)
}

/// Builds the samples for `org` in December of `year`.
pub fn build(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<BTreeMap<String, Id>> {
    let d = |day: u32| -> Result<Date> {
        Date::from_ymd_opt(year, 12, day)
            .ok_or_else(|| Error::internal("зразок фінансових договорів: некоректна дата"))
    };
    let c = CounterpartyData::F;
    let party = |kind: CounterpartyKind, edrpou: &str| {
        Body::new()
            .set(c.kind, kind)
            .set(c.edrpou, edrpou.to_string())
    };
    let lessor = ctx
        .create_catalog_item(
            Counterparty::CODE,
            "",
            "ТОВ «Лізинг-Сервіс» (зразок)",
            party(CounterpartyKind::Legal, "44000000")
                .set(c.vat_payer, false)
                .into(),
        )?
        .id;
    let truck = ctx
        .create_catalog_item(
            engine::assets::FIXED_ASSET,
            "",
            "Вантажівка в лізингу (зразок)",
            // The card has the depreciation fields of mod-assets, which this module does not see.
            // So it takes the values the card declares by default (the method), as a new card in
            // the form would get them, and then those of the sample.
            with_card_defaults(
                ctx,
                engine::assets::FIXED_ASSET,
                json!({"org": org, "inventoryNumber": "ЛЗ-З01", "account": acc::VEHICLES.code(),
                       "expense": {"account": acc::SELLING_EXPENSES.code()}, "usefulLife": 60,
                       "taxGroup": "5", "taxUsefulLife": 60}),
            ),
        )?
        .id;
    let (k, t) = (ContractData::F, ContractTerms::F);
    let uah = |units: i64| CurAmount::uah(Amount::from_int(units));
    // The amounts as the template writes them: `catalog.save` keeps the text of a card's amount.
    let lease_card = Body::new()
        .set(k.org, Ref::new(org))
        .set(k.counterparty, Ref::new(lessor))
        .set(k.kind, CONTRACT_KIND_OTHER.to_string())
        .set(k.activity, CashFlowActivity::Financing)
        .set(t.fin_kind, FinKind::LeaseInFinance)
        .set(t.account, engine::acc::FINANCE_LEASE_LIABILITIES.account())
        .set(t.asset, Ref::new(truck))
        .cur_text(t.fair_value, uah(130_000))
        .cur_text(t.payment_amount, uah(5_000))
        .set(t.payments_count, 24)
        .set(t.rate, Percent::from_int(12))
        .set(t.interest_method, InterestMethod::Periodic)
        .set(t.start_date, d(1)?)
        .set(t.payment_day, PayDay::Last)
        .set(t.first_payment_date, d(31)?)
        .set(t.ownership_transfer, true);
    let lease = ctx
        .create_catalog_item(
            Contract::CODE,
            "",
            "Договір фінансового лізингу № Л-З1 (зразок)",
            lease_card.into(),
        )?
        .id;
    let recognized = Body::of(&RecognitionHeader {
        contract: Ref::new(lease),
        amount: None,
    });
    let recognition = post(ctx, RECOGNITION, org, d(1)?, recognized)?;
    let scheduled = Body::of(&ScheduleHeader {
        contract: Ref::new(lease),
        method: None,
        mode: None,
    });
    let schedule = post(ctx, SCHEDULE_DOC, org, d(1)?, scheduled)?;
    // The dividends need two participants: an individual (fictional РНОКПП with a valid check
    // digit) and a legal entity.
    let person = ctx
        .create_catalog_item(
            Counterparty::CODE,
            "",
            "Учасник Зразковий Іван Петрович (зразок)",
            party(CounterpartyKind::Person, "3066677781").into(),
        )?
        .id;
    let company = ctx
        .create_catalog_item(
            Counterparty::CODE,
            "",
            "ТОВ «Учасник-Інвест» (зразок)",
            party(CounterpartyKind::Legal, "44000001")
                .set(c.vat_payer, false)
                .into(),
        )?
        .id;
    let h = DividendsHeader::F;
    let decided = Body::new()
        .set(
            h.decision,
            "Протокол загальних зборів учасників № 1 (зразок)".to_string(),
        )
        .set(h.profit_period, profit_year(year - 1)?)
        .set(h.distributed, Amount::from_int(100_000));
    let participant = |counterparty: Id, share: i64| {
        Body::new()
            .set(ParticipantRow::F.counterparty, Ref::new(counterparty))
            .set(ParticipantRow::F.share, Percent::from_int(share))
    };
    let participants = Body::new().table(
        DividendsTables::F.participants,
        [participant(person, 60), participant(company, 40)],
    );
    let dividends = post_with(ctx, DIVIDENDS_DOC, org, d(20)?, decided, participants)?;
    Ok(BTreeMap::from([
        (RECOGNITION.to_string(), recognition),
        (SCHEDULE_DOC.to_string(), schedule),
        (DIVIDENDS_DOC.to_string(), dividends),
    ]))
}

/// The profit of `year` (the decisions distribute that of the previous year; the demo too).
pub(crate) fn profit_year(year: i32) -> Result<engine::ports::ProfitPeriod> {
    kernel::Year::new(year)
        .map(engine::ports::ProfitPeriod::of)
        .map_err(|e| Error::internal(e.to_string()))
}
