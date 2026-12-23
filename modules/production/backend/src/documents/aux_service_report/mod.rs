//! «Звіт допоміжного виробництва (розподіл послуг)» (`production.aux_service_report`).
//!
//! An auxiliary division (boiler house, repair shop) reports the services its consumers took, in
//! natural units (kWh, Gcal, standard hours). If the service has a planned price, the document
//! posts the planned cost by articles Дт `<consumer>` [article, division, product] Кт 23
//! [article, auxiliary division, service], and the closing distributes the actual cost of the
//! division by the same quantities (step C-aux). Without a planned price the document has no
//! entries: the whole amount comes from the closing. The cascade method needs every consumer
//! division to close on a higher level than the auxiliary one. Mutual services of auxiliary
//! divisions are not supported.
//!
//! The consumers are the accounts that the credit of 23 corresponds with in Інструкція № 291
//! (рахунок 23: «собівартість виготовлених у допоміжних (підсобних) виробництвах виробів, робіт,
//! послуг»): 23, 24, 91–93, the capital investments 151–153 by their object (НП(С)БО 7 п. 8: the
//! costs of bringing an asset to use make its initial cost; 151 is construction, 152 fixed assets
//! other than buildings) and 949 by its expense item. The document is a primary one: its form «Звіт
//! допоміжного виробництва» (`print`) names the persons who handed over and accepted the services
//! (ст. 9 ч. 2 Закону № 996-XIV).

/// Print forms of the document.
pub mod print {
    pub mod aux_service_report_print;
}

use engine::analytics::{Analytics, CostAddress, DraftAddress, LineRef};
use engine::assets::FixedAsset;
use engine::core_catalogs::{DivisionData, DivisionKind as CoreDivisionKind, ItemKind};
use engine::kinds::{Division, Employee, ExpenseItem, Item};
use engine::prelude::*;
use engine::typed::RegisterRecord;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldEnum, FieldSet, Kind, Ref,
    TypedRow,
};

use super::common::{check_division, check_product, path, row_msg};
use crate::model::SECTION;
use crate::model::articles::{self, code};
use crate::model::divisions::{self, DivisionKind};
use crate::model::fields;
use crate::model::plan::planned;
use crate::registers::AuxRecord;
use engine::acc;

engine::document_kind!(
    /// «Звіт допоміжного виробництва».
    pub AuxServiceReport = "production.aux_service_report"
);
engine::typed_document!(
    AuxServiceReport => header = AuxServiceHeader, tables = AuxServiceTables,
    totals = AuxServiceTotals
);

/// Code of the document type.
pub const AUX_SERVICE_REPORT: &str = AuxServiceReport::CODE;

/// The account of a consumer of the service.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsumerAccount {
    #[value(code = acc::PRODUCTION.code(), label = "23 Виробництво")]
    Production,
    #[value(code = acc::OVERHEADS.code(), label = "91 Загальновиробничі витрати")]
    Overhead,
    #[value(code = acc::ADMINISTRATIVE_EXPENSES.code(), label = "92 Адміністративні витрати")]
    Admin,
    #[value(code = acc::SELLING_EXPENSES.code(), label = "93 Витрати на збут")]
    Selling,
    #[value(code = acc::PRODUCTION_DEFECTS.code(), label = "24 Брак у виробництві")]
    Defects,
    #[value(code = acc::CAPITAL_CONSTRUCTION.code(), label = "151 Капітальне будівництво")]
    CapitalConstruction,
    #[value(
        code = acc::FIXED_ASSET_ACQUISITION.code(),
        label = "152 Придбання (виготовлення) основних засобів"
    )]
    FixedAssetAcquisition,
    #[value(
        code = acc::OTHER_TANGIBLE_ASSET_ACQUISITION.code(),
        label = "153 Придбання (виготовлення) інших необоротних матеріальних активів"
    )]
    OtherTangibleAssetAcquisition,
    #[value(
        code = acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
        label = "949 Інші витрати операційної діяльності"
    )]
    OtherOperatingExpenses,
}

impl ConsumerAccount {
    pub fn account(self) -> engine::typed::Account {
        match self {
            ConsumerAccount::Production => acc::PRODUCTION.account(),
            ConsumerAccount::Overhead => acc::OVERHEADS.account(),
            ConsumerAccount::Admin => acc::ADMINISTRATIVE_EXPENSES.account(),
            ConsumerAccount::Selling => acc::SELLING_EXPENSES.account(),
            ConsumerAccount::Defects => acc::PRODUCTION_DEFECTS.account(),
            ConsumerAccount::CapitalConstruction => acc::CAPITAL_CONSTRUCTION.account(),
            ConsumerAccount::FixedAssetAcquisition => acc::FIXED_ASSET_ACQUISITION.account(),
            ConsumerAccount::OtherTangibleAssetAcquisition => {
                acc::OTHER_TANGIBLE_ASSET_ACQUISITION.account()
            }
            ConsumerAccount::OtherOperatingExpenses => acc::OTHER_OPERATING_EXPENSE_ITEMS.account(),
        }
    }

    /// The capital investment accounts (151–153): the object of a row is required.
    pub const CAPITAL: &'static [&'static str] = &[
        acc::CAPITAL_CONSTRUCTION.code(),
        acc::FIXED_ASSET_ACQUISITION.code(),
        acc::OTHER_TANGIBLE_ASSET_ACQUISITION.code(),
    ];

    /// Whether the account is a capital investment (151–153, Інструкція № 291 рахунок 15: the
    /// analytics is the object of the investments, no expense item).
    pub fn is_capital(self) -> bool {
        match self {
            ConsumerAccount::CapitalConstruction
            | ConsumerAccount::FixedAssetAcquisition
            | ConsumerAccount::OtherTangibleAssetAcquisition => true,
            ConsumerAccount::Production
            | ConsumerAccount::Overhead
            | ConsumerAccount::Admin
            | ConsumerAccount::Selling
            | ConsumerAccount::Defects
            | ConsumerAccount::OtherOperatingExpenses => false,
        }
    }
}

/// Accounts of the consumers.
pub const CONSUMER_ACCOUNTS: &[(&str, &str)] = ConsumerAccount::OPTIONS;

/// The header of «Звіт допоміжного виробництва». The division of the header (`division`) is the
/// auxiliary division that renders the service; the division of a row is its consumer. The register
/// keeps them as `auxDivision` and `consumerDivision`. The service is the item of the header
/// (`item`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AuxServiceHeader {
    #[field(
        label = "Допоміжний підрозділ",
        rename = "division",
        hint = "Підрозділ виду «Допоміжне виробництво»: котельня, ремонтний цех",
        meta = auxiliary_division
    )]
    pub aux_division: Ref<Division>,
    #[field(
        label = "Послуга",
        rename = "item",
        hint = "Номенклатура виду «Послуга»: пара, електроенергія, ремонт",
        meta = fields::service_item
    )]
    pub service: Ref<Item>,
    /// Who handed the services over (ст. 9 ч. 2 Закону № 996-XIV: the position and name of the
    /// person responsible for the operation): an employee record working on the date of the report.
    #[field(
        label = "Здав",
        hint = "Зазвичай керівник допоміжного підрозділу — працівник, який працює на дату звіту; друк бере ім'я й посаду з його картки",
        facet = "Керівництво",
        meta = engine::people::signer
    )]
    pub handed_by: Option<Ref<Employee>>,
}

/// A row of «Прийняли»: a person who accepted the services, either the head of a consumer division
/// or a responsible person. Several consumers mean several persons, so this is a table of employee
/// records, not a single field.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AcceptorLine {
    #[field(
        label = "Працівник",
        hint = "Керівник підрозділу-споживача або відповідальна особа — працівник, який працює на дату звіту",
        meta = engine::people::signer
    )]
    pub employee: Ref<Employee>,
}

/// Limits a division field to the auxiliary divisions of production.
fn auxiliary_division(f: FieldMeta) -> FieldMeta {
    fields::division_choices(f).choice(
        ChoiceParam::values(DivisionData::F.kind.name(), &[CoreDivisionKind::Auxiliary.code()])
            .message(
                "Підрозділ «{value}» не допоміжний. Звіт складає допоміжний підрозділ (вид «Допоміжне виробництво» у довіднику «Підрозділи»)",
            ),
    )
}

/// A row of «Споживачі»: a consumer of the service, given by its cost address (the account and its
/// analytics: the division and the product on 23, 24, 91; the expense item on all but 151–153; the
/// object of capital investments on 151–153) and the quantity. The division of the address is the
/// consumer (see [`AuxServiceHeader`]).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ConsumerLine {
    /// `validate` checks «not the auxiliary division itself» and «a product on 24»; the platform
    /// (the parts of the address) checks the values the account does not carry, the division
    /// required on 23, 24, 91 and the object on 151–153.
    #[field(label = "Рахунок споживача", meta = consumer_address)]
    pub expense: CostAddress,
    #[field(label = "Кількість")]
    pub qty: Qty,
    #[field(label = "Сума за плановою", read_only)]
    pub planned_amount: Option<Amount>,
}

impl ConsumerLine {
    /// The consumer's account; `None` if the account is not in the list (the address choice rejects
    /// it on save).
    pub fn account(&self) -> Option<ConsumerAccount> {
        ConsumerAccount::parse(self.expense.account.code())
    }
}

/// The cost address of a consumer: the account out of [`ConsumerAccount`] and its parts.
fn consumer_address(f: FieldMeta) -> FieldMeta {
    let accounts: Vec<&str> = ConsumerAccount::ALL.iter().map(|a| a.code()).collect();
    f.address_account(|a| {
        a.choice(ChoiceParam::values(engine::meta::ACCOUNT_PARAM, &accounts).message(
            "Рахунок {value} не споживає послуг допоміжного виробництва: оберіть 23, 24, 91, 92, 93, 151–153 або 949",
        ))
    })
    .address_part::<Division>("Підрозділ-споживач", |p| {
        fields::division_choices(p)
            .required()
            .hint("Для рахунків 23, 24 і 91: підрозділ, що споживає послугу")
    })
    .address_part::<Item>("Продукт", |p| {
        fields::output_product(p).hint("Для рахунків 23 і 24 (на 24 — обов'язковий)")
    })
    .address_part::<ExpenseItem>("Стаття витрат", |p| {
        fields::article_choices(p).hint("Для всіх рахунків, крім 151–153")
    })
    .address_part::<FixedAsset>("Об'єкт капітальних інвестицій", |p| {
        p.required().hint(
            "Для рахунків 151–153: об'єкт будівництва чи основний засіб, на який надано послуги",
        )
    })
    .derived_part(
        CONSUMER_ITEM,
        &format!("analytics.{}", ExpenseItem::CODE),
        &[ConsumerLine::F.expense.name()],
    )
}

/// The rule for a consumer's expense item (the part `analytics.expense_item` of its cost address,
/// once the account is entered): the module's «Послуги допоміжних виробництв». 151–153 have the
/// object of the investments, not an item, so they get nothing.
pub const CONSUMER_ITEM: &str = "production.auxConsumerItem";

/// [`CONSUMER_ITEM`] for the row of `scope`.
pub(crate) fn derive_consumer_item(
    ctx: &engine::ReadCtx<'_>,
    s: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    use engine::analytics::DraftAddress;
    let Some(row) = s.row else {
        return Ok(None);
    };
    let capital = row
        .address_account(ConsumerLine::F.expense)
        .and_then(ConsumerAccount::parse)
        .is_some_and(ConsumerAccount::is_capital);
    if capital {
        return Ok(Some(Value::Null));
    }
    Ok(ctx
        .catalog_by_code(ExpenseItem::CODE, code::AUX_SERVICES)?
        .map(|a| Value::String(a.id.to_string())))
}

/// The table parts of «Звіт допоміжного виробництва».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct AuxServiceTables {
    #[table(label = "Споживачі")]
    pub consumers: Vec<ConsumerLine>,
    /// The persons who accepted the services (they sign the form under «Прийняли»).
    #[table(label = "Прийняли")]
    pub accepted_by: Vec<AcceptorLine>,
}

/// The totals: the planned cost of the services.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct AuxServiceTotals {
    #[field(no_meta)]
    pub total: Option<Amount>,
}

const H: <AuxServiceHeader as FieldSet>::Ids = AuxServiceHeader::F;
const C: <ConsumerLine as FieldSet>::Ids = ConsumerLine::F;

/// «Звіт допоміжного виробництва».
pub struct AuxServiceReportType;

impl DocumentType for AuxServiceReportType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            AUX_SERVICE_REPORT,
            "Звіт допоміжного виробництва",
            "Звіти допоміжного виробництва",
        )
        .total_labels(&[engine::meta::total_labels::TOTAL])
        .moves(&[AuxRecord::CODE])
        .number_prefix("ДП-")
        .header_of::<AuxServiceHeader>()
        .tables_of::<AuxServiceTables>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let plan = match doc.header.read(H.service)? {
            Some(s) => planned(ctx, &doc.org, s, doc.date)?,
            None => None,
        };
        let mut total = Amount::ZERO;
        for row in doc.rows_mut(AuxServiceTables::F.consumers.name()) {
            let capital = row
                .address_account(C.expense)
                .and_then(ConsumerAccount::parse)
                .is_some_and(ConsumerAccount::is_capital);
            if capital {
                // 151–153 have the object of the investments, not an expense item, so even an item
                // chosen by hand is cleared; the item of another account is derived
                // ([`CONSUMER_ITEM`]).
                row.set_address_value(C.expense, ExpenseItem::CODE, None);
            }
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            let qty = row.read(C.qty)?.unwrap_or(Qty::ZERO);
            let amount: Amount = plan
                .as_ref()
                .map(|p| p.amounts(qty).iter().map(|(_, a)| *a).sum())
                // saturate: a blank field of a draft counts as zero, as in the form and in the
                // recalculation
                .unwrap_or(Amount::ZERO);
            row.write(C.planned_amount, amount);
            total += amount;
        }
        AuxServiceTotals { total: Some(total) }.write(&mut doc.totals);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let chart = ctx.chart()?;
        let h = AuxServiceHeader::read(&doc.header)?;
        let (division, service) = (h.aux_division, h.service);
        let plan = planned(ctx, &doc.org, service, doc.date)?;
        let default_item = Ref::new(articles::required_item(ctx, code::AUX_SERVICES)?);
        let content = format!(
            "Послуги допоміжного виробництва за плановою, {}",
            doc.number
        );
        let table = AuxServiceTables::F.consumers;
        let mut set = MovementSet::new();
        for (i, row) in doc.table(table)?.into_iter().enumerate() {
            let line = LineRef::new(table.name(), i);
            let consumer_account = row.account().ok_or_else(|| {
                Error::field(
                    line.path(C.expense.name()),
                    format!(
                        "Рахунок {} не споживає послуг допоміжного виробництва",
                        row.expense.account.code()
                    ),
                )
            })?;
            let account = consumer_account.code();
            let values = &row.expense.analytics;
            let consumer = values.get(Division::CODE).map(Ref::<Division>::new);
            let product = values.get(Item::CODE).map(Ref::<Item>::new);
            // 151–153: the object of the investments instead of an expense item
            let capital = consumer_account.is_capital();
            let expense_item = (!capital).then(|| {
                values
                    .get(ExpenseItem::CODE)
                    // saturate: a row without an expense item takes the item of the auxiliary
                    // services (the default)
                    .map_or(default_item, Ref::<ExpenseItem>::new)
            });
            let asset = values
                .get(FixedAsset::CODE)
                .map(Ref::<FixedAsset>::new)
                .filter(|_| capital);
            let analytics = match expense_item {
                Some(e) => Analytics::of([(ExpenseItem::CODE, e.id())])?.over(values),
                None => values.clone(),
            };
            let qty = row.qty;
            // saturate: a service without a planned cost has none
            let amounts = plan.as_ref().map(|p| p.amounts(qty)).unwrap_or_default();
            let total: Amount = amounts.iter().map(|(_, a)| *a).sum();
            for (article, amount) in &amounts {
                set.entry(
                    GlEntry::between(
                        consumer_account.account(),
                        acc::PRODUCTION.account(),
                        *amount,
                    )
                    .dr_analytics(&chart, &analytics)
                    .from_line(line)
                    .cr_by_kind(
                        &chart,
                        crate::domain::calc::sub_ids(&[
                            (ExpenseItem::CODE, article.to_string()),
                            (Division::CODE, division.to_string()),
                            (Item::CODE, service.to_string()),
                        ])?,
                    )
                    // A service to a division of the main production: a turnover of 23.
                    .internal_turnover()
                    .content(content.clone()),
                );
            }
            set.movement(
                AuxRecord {
                    aux_division: Some(division),
                    service: Some(service),
                    consumer_account: Some(account.to_string()),
                    consumer_division: consumer,
                    consumer_product: product,
                    expense_item,
                    asset,
                    qty,
                    planned_amount: total,
                }
                .receipt(),
            );
        }
        Ok(set)
    }
}

/// The invariants of «Звіт допоміжного виробництва» (`engine::typed::DocInvariants`):
/// an auxiliary division, a service, the consumers with the analytics of their accounts, closed
/// on a later level than the auxiliary division.
impl DocInvariants for AuxServiceReport {
    type Reading = DocDraft<AuxServiceReport>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let h = &doc.header;
        let table = AuxServiceTables::F.consumers;
        let (name, label) = (table.name(), table.label());
        let rows = &doc.tables.consumers;
        let division = h.aux_division;
        let aux = check_division(ctx, &doc.doc, H.aux_division.name(), division, errors)?;
        if let Some(d) = &aux
            && divisions::kind_of(d)? != DivisionKind::Auxiliary
        {
            errors.push(FieldError::new(
                H.aux_division.name(),
                format!(
                    "Підрозділ «{}» не допоміжний. Звіт складає допоміжний підрозділ (вид «Допоміжне виробництво» у довіднику «Підрозділи»)",
                    d.name
                ),
            ));
        }
        check_product(
            ctx,
            H.service.name(),
            None,
            h.service,
            &[ItemKind::Service],
            errors,
        )?;
        if rows.is_empty() {
            errors.push(FieldError::new(name, "Додайте споживачів послуги"));
        }
        let aux_level = match division {
            Some(d) => {
                Some(divisions::settings(ctx, &doc.doc.org, Some(d), doc.doc.date)?.closing_level)
            }
            None => None,
        };
        for (i, row) in rows.iter().enumerate() {
            // The platform reports a missing division on 23, 24, 91, a missing object on 151–153
            // and values the account does not carry as errors of the address parts.
            let address = row.expense.as_ref();
            let account = address.and_then(|a| ConsumerAccount::parse(a.account.code()));
            let value = |kind: &str| address.and_then(|a| a.analytics.get(kind));
            let consumer = value(Division::CODE).map(Ref::<Division>::new);
            let product = value(Item::CODE).map(Ref::<Item>::new);
            let part = |kind: &str| {
                path(
                    name,
                    i,
                    &format!(
                        "{}.{}",
                        C.expense.name(),
                        engine::meta::address_part_name(kind)
                    ),
                )
            };
            let at_division = part(Division::CODE);
            let at_product = part(Item::CODE);
            if account == Some(ConsumerAccount::Defects) && product.is_none() {
                errors.push(FieldError::new(
                    &at_product,
                    row_msg(label, i, "для рахунку 24 вкажіть продукт"),
                ));
            }
            check_product(
                ctx,
                &at_product,
                Some((label, i)),
                product,
                fields::OUTPUT_KINDS,
                errors,
            )?;
            if let Some(c) = check_division(ctx, &doc.doc, &at_division, consumer, errors)? {
                if Some(c.id) == division.map(|d| d.id()) {
                    errors.push(FieldError::new(
                        &at_division,
                        row_msg(label, i, "допоміжний підрозділ не споживає власну послугу: взаємні послуги не підтримуються"),
                    ));
                } else if let Some(al) = aux_level {
                    let cl =
                        divisions::settings(ctx, &doc.doc.org, Some(Ref::new(c.id)), doc.doc.date)?
                            .closing_level;
                    if cl <= al {
                        errors.push(FieldError::new(
                            &at_division,
                            row_msg(
                                label,
                                i,
                                &format!(
                                    "підрозділ «{}» закривається на рівні {cl}, а допоміжний «{}» — на рівні {al}. Споживач має закриватися пізніше: встановіть йому рівень більший за {al} (документ «Налаштування виробничого підрозділу»)",
                                    c.name,
                                    // saturate: a division without a name shows blank
                                    aux.as_ref().map(|a| a.name.as_str()).unwrap_or("")
                                ),
                            ),
                        ));
                    }
                }
            }
            if !row.qty.is_some_and(|v| v.is_positive()) {
                errors.push(FieldError::new(
                    path(name, i, C.qty.name()),
                    row_msg(label, i, "кількість має бути більшою за нуль"),
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type with its print form and invariants.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.derive_rule(
        CONSUMER_ITEM,
        engine::meta::derived::or_undecided(derive_consumer_item),
    );
    m.document(AuxServiceReportType)
        .place(SECTION, 30)
        .print(print::aux_service_report_print::AuxServiceReportPrint)
        .typed::<AuxServiceReport>()
        .invariants();
}
