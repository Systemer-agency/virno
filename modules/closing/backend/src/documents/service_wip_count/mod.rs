//! «Інвентаризація незавершених послуг» (`closing.service_wip_count`): the count in which the
//! commission records, object by object, the work in progress of services not yet handed over: the
//! costs on 23 of unfinished services for which no revenue has been recognized yet (НП(С)БО 9
//! «Запаси» п. 6; Положення про інвентаризацію активів та зобов'язань, наказ Мінфіну від 02.09.2014
//! № 879, розд. III п. 4.6: the unfinished work, its stage and degree of completion). It is the
//! document for an organization without the production module; the production module has its own
//! «Інвентаризація незавершеного виробництва».
//!
//! A row names a cost object (the service or project of the subconto «Номенклатура» of 23, or
//! nothing for the pool «без об'єкта») and the amount that stays on 23. The step
//! `closing.services_cost` of the document's month reads it through the port
//! `engine::ports::WipCount`: the counted amount takes priority over the step's calculation, even
//! when it is 0,00; in a month with revenue the rest of the object goes to 903. A row may instead
//! write off the whole work in progress of the object, regardless of revenue: the contract is
//! completed and its revenue was recognized earlier (НП(С)БО 16 п. 7), or recovery of the costs is
//! not probable (НП(С)БО 15 п. 14).
//!
//! The document posts no entries: the closing step moves the costs.

pub mod print {
    pub mod service_wip_list;
}

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::acc;
use engine::accounting::analytics::object::AnalyticObject;
use engine::core_catalogs::{ItemData, ItemKind};
use engine::kinds::Item;
use engine::ports::{CostObjectKey, CountedWip, WipCount, WipWriteOff, counted_object_key};
use engine::prelude::*;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldEnum, Kind, Ref, TypedRow,
};

use crate::model::MODULE;

engine::document_kind!(
    /// «Інвентаризація незавершених послуг».
    pub ServiceWipCount = "closing.service_wip_count"
);
engine::typed_document!(
    ServiceWipCount => header = ServiceWipHeader, tables = ServiceWipTables, totals = ServiceWipTotals
);

/// Code of the document type.
pub const SERVICE_WIP_COUNT: &str = ServiceWipCount::CODE;
const SERVICES_LABEL: &str = "Незавершені послуги";

/// Marks a row that writes off the whole work in progress of its object.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceWipWriteOff {
    /// НП(С)БО 16 п. 7: the costs that came after the revenue of a completed contract.
    #[value(
        code = "COMPLETED",
        label = "Договір завершено — списати на собівартість"
    )]
    Completed,
    /// НП(С)БО 15 п. 14: «дохід не визнається, а зазнані витрати визнаються витратами звітного
    /// періоду».
    #[value(
        code = "UNRECOVERABLE",
        label = "Відшкодування не очікується — списати на собівартість"
    )]
    Unrecoverable,
}

impl ServiceWipWriteOff {
    fn port(self) -> WipWriteOff {
        match self {
            ServiceWipWriteOff::Completed => WipWriteOff::Completed,
            ServiceWipWriteOff::Unrecoverable => WipWriteOff::Unrecoverable,
        }
    }
}

/// The header: the order of the count (Положення № 879, розд. II п. 1).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ServiceWipHeader {
    #[field(
        label = "Номер наказу про інвентаризацію",
        hint = "Розпорядчий документ керівника про інвентаризацію (Положення № 879, розд. II п. 1)",
        facet = "Підстава"
    )]
    pub order_number: Option<String>,
    #[field(label = "Дата наказу", facet = "Підстава")]
    pub order_date: Option<NaiveDate>,
}

/// A row: the work in progress of one object of costs.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ServiceWipRow {
    /// The row's cost object. The row key is taken from it first, then from the item
    /// ([`engine::ports::counted_object_key`]).
    #[field(
        label = "Об'єкт витрат",
        hint = "Проєкт, замовлення — об'єкт витрат аналітики. Порожньо — за продукцією чи послугою рядка"
    )]
    pub cost_object: Option<Ref<AnalyticObject>>,
    #[field(
        label = "Продукція, послуга",
        meta = item_choices,
        hint = "Послуга чи проєкт з аналітики «Номенклатура» рахунку 23 — коли об'єкт витрат не вказано. Обидва порожні — витрати на 23 без об'єкта"
    )]
    pub item: Option<Ref<Item>>,
    #[field(label = "Стан робіт", hint = "Етап, що не здано, і ступінь готовності")]
    pub work_state: Option<String>,
    #[field(
        label = "Витрати на рахунку 23",
        read_only,
        hint = "Сальдо рахунку 23 за об'єктом на дату інвентаризації"
    )]
    pub wip_costs: Option<Amount>,
    #[field(label = "Незавершене виробництво")]
    pub wip_amount: Amount,
    #[field(
        label = "Списати на собівартість",
        hint = "Увесь залишок об'єкта — на 903 у місяці документа, незалежно від доходу"
    )]
    pub wip_write_off: Option<ServiceWipWriteOff>,
}

/// The table parts of the count: the services in progress and the commission that signs it (the
/// organization's employee records, `engine::people::CommissionMember`).
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct ServiceWipTables {
    #[table(label = SERVICES_LABEL)]
    pub wip_services: Vec<ServiceWipRow>,
    #[table(label = engine::people::COMMISSION_LABEL)]
    pub commission: Vec<engine::people::CommissionMember>,
}

/// The totals of `recalc`.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct ServiceWipTotals {
    #[field(label = "Витрати на рахунку 23")]
    pub wip_costs: Option<Amount>,
    #[field(label = "Незавершене виробництво")]
    pub wip_amount: Option<Amount>,
}

/// The choice of a row's object: a service (a project), by the kind of the item. The filter is
/// soft, because the products of a manual operation or a write-off are objects of 23 too.
fn item_choices(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::values(ItemData::F.kind.name(), &[ItemKind::Service.code()])
            .soft()
            .message("«{value}» — не послуга: об'єктом витрат на рахунку 23 зазвичай є послуга чи проєкт"),
    )
}

/// An amount of a row as entered: a blank one is 0,00 (nothing counted, nothing on 23).
pub(crate) fn entered(a: Option<Amount>) -> Amount {
    match a {
        Some(a) => a,
        None => Amount::ZERO,
    }
}

/// What a row names: its cost object and its item.
type RowObject = (Option<Ref<AnalyticObject>>, Option<Ref<Item>>);

/// The key of a row: its cost object, else its item, else the pool.
fn key_of((object, item): RowObject) -> CostObjectKey {
    counted_object_key(object, item)
}

/// The costs on 23 of a row's object at the end of the count day (`None`: the pool «без об'єкта»):
/// its debit less its credit from the start, read through the partial indexes of the third subconto
/// of 23 (`BoundedReads::account_turnover_by_third`). The read is bounded by the object, so the
/// form shows the costs as the row is entered. The amount equals the net of the object's balance
/// rows of 23 by its three subcontos (`queries::services_cost::balances`), which reads the whole
/// account.
///
/// For a row with a cost object it is the net of 23 of that cost object, from the monthly folds
/// (`BoundedReads::cost_object_net`).
fn costs_of(
    r: &dyn BoundedReads,
    org: &Id,
    date: Date,
    (object, item): RowObject,
) -> Result<Amount> {
    if let Some(object) = object {
        return r.cost_object_net(org, acc::PRODUCTION.code(), object.into(), date);
    }
    let (dr, cr) = r.account_turnover_by_third(
        org,
        acc::PRODUCTION.code(),
        item.map(engine::typed::AnyItemRef::from),
        None,
        MomentBound::end_of_day(date),
    )?;
    Ok(dr - cr)
}

impl DocumentType for ServiceWipCount {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            SERVICE_WIP_COUNT,
            "Інвентаризація незавершених послуг",
            "Інвентаризації незавершених послуг",
        )
        .number_prefix("ІНП-")
        .totals_of::<ServiceWipTotals>()
        .header_of::<ServiceWipHeader>()
        .tables_of::<ServiceWipTables>()
    }

    /// Fills the costs on 23 of every row at the end of the count day, and the totals of the rows.
    /// The read is bounded by the object of the row ([`costs_of`]), so the costs are live in the
    /// form.
    fn fill(&self, r: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let table = ServiceWipTables::F.wip_services;
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let rows = doc.table_draft(table).value;
        let (org, date) = (doc.org, doc.date);
        let (mut balance, mut total) = (Amount::ZERO, Amount::ZERO);
        for (row, d) in doc.rows_mut(table.name()).iter_mut().zip(&rows) {
            let costs = costs_of(r, &org, date, (d.cost_object, d.item))?;
            row.write(ServiceWipRow::F.wip_costs, costs);
            balance += costs;
            total += entered(d.wip_amount);
        }
        let t = ServiceWipTotals::F;
        doc.totals.write(t.wip_costs, balance);
        doc.totals.write(t.wip_amount, total);
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        // The count is the basis of the closing step; it posts nothing by itself.
        Ok(MovementSet::new())
    }
}

/// The invariants: at least one row, each object listed once, an amount that is not negative and
/// not above the object's costs on 23, and a row that writes off keeps nothing.
impl DocInvariants for ServiceWipCount {
    type Reading = DocDraft<ServiceWipCount>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        engine::people::check_commission(
            ServiceWipTables::F.commission,
            &doc.tables.commission,
            // The document has no materially responsible person.
            None,
            errors,
        );
        let table = ServiceWipTables::F.wip_services;
        let f = ServiceWipRow::F;
        let rows = &doc.tables.wip_services;
        // Where the production module keeps 23 itself, the step `closing.services_cost` is skipped
        // and this count would change nothing.
        if crate::closing::overhead_distributed_elsewhere(ctx, &doc.doc.org, doc.doc.date)? {
            errors.push(FieldError::new(
                table.name(),
                "рахунок 23 веде модуль «Виробництво»: незавершене виробництво фіксує його «Інвентаризація незавершеного виробництва», а не інвентаризація незавершених послуг",
            ));
            return Ok(());
        }
        if rows.is_empty() {
            errors.push(FieldError::new(
                table.name(),
                "Додайте хоча б одну незавершену послугу",
            ));
        }
        let mut seen: BTreeMap<CostObjectKey, usize> = BTreeMap::new();
        for (i, row) in rows.iter().enumerate() {
            let key = key_of((row.cost_object, row.item));
            if let Some(first) = seen.get(&key) {
                let text = format!("цей об'єкт витрат уже вказано в рядку {}", first + 1);
                errors.push(if row.cost_object.is_some() {
                    table.row_error(i, f.cost_object, text)
                } else {
                    table.row_error(i, f.item, text)
                });
                continue;
            }
            seen.insert(key.clone(), i);
            let amount = entered(row.wip_amount);
            if amount.is_negative() {
                errors.push(table.row_error(
                    i,
                    f.wip_amount,
                    "незавершене виробництво не може бути від'ємним",
                ));
            }
            if row.wip_write_off.is_some() && !amount.is_zero() {
                errors.push(table.row_error(
                    i,
                    f.wip_amount,
                    "рядок списує на собівартість увесь залишок об'єкта — незавершене виробництво має бути 0,00",
                ));
            }
            let balance = costs_of(ctx, &doc.doc.org, doc.doc.date, (row.cost_object, row.item))?
                .max_of(Amount::ZERO);
            if amount > balance {
                errors.push(table.row_error(
                    i,
                    f.wip_amount,
                    format!(
                        "незавершене виробництво {} більше за витрати об'єкта на рахунку 23 {} на дату інвентаризації (НП(С)БО 9 п. 6)",
                        kernel::format_amount_ua(amount),
                        kernel::format_amount_ua(balance)
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// The closing module's source of counts (`engine::ports::WipCount`): for each object, the latest
/// posted count of the period that names it.
pub struct ServiceWipCounts;

impl WipCount for ServiceWipCounts {
    fn counted(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        from: Date,
        to: Date,
    ) -> Result<Vec<CountedWip>> {
        let mut out: BTreeMap<CostObjectKey, CountedWip> = BTreeMap::new();
        let mut docs = ctx.all_documents(&DocFilter {
            org: Some(*org),
            types: Some(vec![SERVICE_WIP_COUNT.to_string()]),
            from: Some(from),
            to: Some(to),
            status: Some(DocStatus::Posted),
            include_deleted: Some(false),
            ..Default::default()
        })?;
        // the latest first
        docs.sort_by_key(|d| std::cmp::Reverse(d.moment()));
        for doc in docs {
            for row in doc.table(ServiceWipTables::F.wip_services)? {
                let key = key_of((row.cost_object, row.item));
                out.entry(key.clone()).or_insert(CountedWip {
                    key,
                    amount: row.wip_amount,
                    write_off: row.wip_write_off.map(ServiceWipWriteOff::port),
                });
            }
        }
        Ok(out.into_values().collect())
    }
}

/// Registers the document type with its invariants and its print form, and its counts as a
/// source of the port `WipCount`.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(ServiceWipCount)
        .place(MODULE, 35)
        .print(print::service_wip_list::ServiceWipList)
        .typed::<ServiceWipCount>()
        .invariants();
    m.contribute::<dyn WipCount>(ServiceWipCounts);
}
