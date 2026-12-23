//! Rules shared by several documents of the module: field paths and messages for table rows; the
//! checks of divisions, products and materials; the default division and expense item; the estimate
//! and costing requests for issued materials; the receipt of a batch into `stock` (the core's stock
//! service, `engine::stock`).

use engine::acc;
use engine::analytics::{Analytics, CostAddress};
use engine::core_catalogs::ItemKind;
use engine::kinds::{Division, ExpenseItem, Item, Warehouse};
use engine::prelude::*;
use engine::stock::{StockMove, item_accounts};
use engine::typed::RegisterRecord;
use engine::typed::{Account, FieldId, FieldName, Kind, Ref, TypedRow};

use super::production_order::{ProductionOrder, ProductionOrderHeader};
use crate::model::articles::{self, code};
use crate::model::catalogs::prod_bom::{self, Spec};
use crate::model::divisions::{self, DivisionKind};
use crate::model::fields::kind_label;
use crate::registers::IssueRecord;

/// The attribute «стан» of a chosen document (an attribute of the platform, not a field).
const STATUS: &str = "$status";

/// The production order choices of an issue or an output: posted, of the same division (the
/// document's `division` field), preferably of the same product; the division and the product are
/// taken from the order.
pub(crate) fn order_choices(
    f: FieldMeta,
    division: FieldId<Ref<Division>, impl Sized>,
) -> FieldMeta {
    f.choice(ChoiceParam::values(STATUS, &["POSTED"]).message("{value} не проведено"))
        .choice(
            ChoiceParam::field(ProductionOrderHeader::F.division.name(), division)
                .message("{value} оформлено для іншого підрозділу"),
        )
}

/// Field path of a table row: `materials[2].qty`.
pub(crate) fn path(table: &str, i: usize, field: &str) -> String {
    format!("{table}[{i}].{field}")
}

/// Message prefix of a table row: «Матеріали, рядок 3: …».
pub(crate) fn row_msg(label: &str, i: usize, msg: &str) -> String {
    format!("{label}, рядок {}: {msg}", i + 1)
}

/// An item of the catalog `item`, or `None` for an empty / unknown reference.
pub(crate) fn item(
    ctx: &dyn engine::BoundedReads,
    id: Option<Ref<Item>>,
) -> Result<Option<CatalogItem>> {
    match id {
        Some(r) => Ok(ctx
            .catalog_item_opt(&r.id())?
            .filter(|i| i.catalog_type == Item::CODE)),
        None => Ok(None),
    }
}

/// Stock account of an item under the policy of the date (`item.stockAccount` or by kind).
pub(crate) fn stock_account(
    ctx: &dyn PostingReads,
    org: &Id,
    item: &CatalogItem,
    date: Date,
) -> Result<Account> {
    let policy = ctx.policy(org, date)?;
    item_accounts(item, &policy)?
        .stock
        .map(|a| a.into_account())
        .ok_or_else(|| {
            Error::validation(format!(
                "«{}» — послуга, її не обліковують на складі",
                item.name
            ))
        })
}

/// Checks a division reference: it exists, belongs to the organization and is not a group.
pub(crate) fn check_division(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    field: &str,
    division: Option<Ref<Division>>,
    errors: &mut Vec<FieldError>,
) -> Result<Option<CatalogItem>> {
    let Some(r) = division else { return Ok(None) };
    match ctx.catalog_item_opt(&r.id())? {
        Some(d) if d.catalog_type == Division::CODE && d.is_group => {
            errors.push(FieldError::new(
                field,
                format!("«{}» — група підрозділів, оберіть підрозділ", d.name),
            ));
            Ok(None)
        }
        Some(d) if d.catalog_type == Division::CODE && d.org.is_some_and(|o| o != doc.org) => {
            errors.push(FieldError::new(
                field,
                format!("Підрозділ «{}» належить іншій організації", d.name),
            ));
            Ok(None)
        }
        Some(d) if d.catalog_type == Division::CODE => Ok(Some(d)),
        _ => {
            errors.push(FieldError::new(
                field,
                "Оберіть підрозділ з довідника «Підрозділи»",
            ));
            Ok(None)
        }
    }
}

/// Checks that an item is a product of production (product, semi or service as allowed) and
/// not a group.
pub(crate) fn check_product(
    ctx: &dyn engine::BoundedReads,
    field: &str,
    prefix: Option<(&str, usize)>,
    id: Option<Ref<Item>>,
    allowed: &[ItemKind],
    errors: &mut Vec<FieldError>,
) -> Result<Option<CatalogItem>> {
    let msg = |m: String| match prefix {
        Some((label, i)) => row_msg(label, i, &m),
        None => m,
    };
    let Some(it) = item(ctx, id)? else {
        if id.is_some() {
            errors.push(FieldError::new(field, msg("оберіть номенклатуру".into())));
        }
        return Ok(None);
    };
    if it.is_group {
        errors.push(FieldError::new(
            field,
            msg(format!(
                "«{}» — група номенклатури, оберіть позицію",
                it.name
            )),
        ));
        return Ok(None);
    }
    let kind = ItemKind::of(&it)?;
    if !allowed.contains(&kind) {
        let what = allowed
            .iter()
            .map(|k| kind_label(*k))
            .collect::<Vec<_>>()
            .join(", ");
        errors.push(FieldError::new(
            field,
            msg(format!(
                "«{}» має вид «{}»; тут допускається: {what}. Змініть вид номенклатури в довіднику",
                it.name,
                kind_label(kind)
            )),
        ));
        return Ok(None);
    }
    Ok(Some(it))
}

/// The default expense item of an issued material: the article from the product's specification,
/// otherwise `semis_own` for semi-finished products, `overhead_materials` for 91,
/// `production_materials` for the rest.
pub(crate) fn default_expense_item(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    date: Date,
    account: &str,
    material: &CatalogItem,
    product: Option<Ref<Item>>,
) -> Result<Option<Ref<ExpenseItem>>> {
    if account == acc::PRODUCTION.code()
        && let Some(p) = product
        && let Some(spec) = crate::model::catalogs::prod_bom::spec_for(ctx, org, p, date)?
        && let Some(e) = spec
            .materials
            .iter()
            .find(|m| m.item.id() == material.id)
            .and_then(|m| m.expense_item)
    {
        return Ok(Some(e));
    }
    let c = if account == acc::OVERHEADS.code() {
        code::OVERHEAD_MATERIALS
    } else if ItemKind::of(material)? == ItemKind::Semi {
        code::SEMIS_OWN
    } else {
        code::PRODUCTION_MATERIALS
    };
    Ok(ctx
        .catalog_by_code(ExpenseItem::CODE, c)?
        .map(|i| Ref::new(i.id)))
}

/// Estimates the cost of issuing the rows of `table` (columns `item`, `qty`) from `warehouse` at
/// the moment of the document, through the costing port of the core
/// (`engine::stock::estimate_issues`, the same estimate the warehouse documents show). Writes the
/// `estimate` field of each row and returns the total.
pub(crate) fn estimate_issues(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
    table: &str,
    estimate: FieldId<Amount, impl Sized>,
    warehouse: Option<Ref<Warehouse>>,
) -> Result<engine::stock::Estimated<Amount>> {
    let costs = engine::stock::estimate_issues(ctx, doc, table, warehouse.map(|w| w.id()))?;
    let mut total = engine::stock::Estimated::default();
    for (row, cost) in doc.rows_mut(table).iter_mut().zip(costs) {
        match cost {
            Some(cost) => {
                row.write(estimate, cost.estimate());
                total += cost;
            }
            None => {
                row.shift_remove(estimate.name());
            }
        }
    }
    Ok(total)
}

/// A row of a materials table (of a requisition or of the backflush of an output) as the shared
/// rules read it: the material, the quantity, the product it is written off to, the article.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MaterialLine {
    pub item: Option<Ref<Item>>,
    pub qty: Qty,
    pub product: Option<Ref<Item>>,
    pub expense_item: Option<Ref<ExpenseItem>>,
}

/// The field keys of a materials table (for the error paths).
#[derive(Debug, Clone, Copy)]
pub(crate) struct MaterialKeys {
    pub item: FieldName,
    pub qty: FieldName,
    pub expense_item: FieldName,
}

/// Checks the materials table of a requisition or a backflush: each row is a stock item that is not
/// a good (goods are written off by «Списання товарів») and not the product itself, with a positive
/// quantity and an expense item that is not a group.
pub(crate) fn check_materials(
    ctx: &dyn engine::BoundedReads,
    lines: &[MaterialLine],
    table: &str,
    label: &str,
    keys: MaterialKeys,
    header_product: Option<Ref<Item>>,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    for (i, row) in lines.iter().enumerate() {
        let product = row.product.or(header_product);
        if let Some(it) = item(ctx, row.item)? {
            let kind = ItemKind::of(&it)?;
            if it.is_group {
                errors.push(FieldError::new(
                    path(table, i, keys.item.name()),
                    row_msg(
                        label,
                        i,
                        &format!("«{}» — група номенклатури, оберіть позицію", it.name),
                    ),
                ));
            } else if kind == ItemKind::Goods {
                errors.push(FieldError::new(
                    path(table, i, keys.item.name()),
                    row_msg(
                        label,
                        i,
                        &format!(
                            "«{}» — товар (281). Товари у виробництво передають документом «Списання товарів» з підставою «Передача у виробництво» або змінюють вид номенклатури на «Сировина й матеріали»",
                            it.name
                        ),
                    ),
                ));
            } else if kind == ItemKind::Service {
                errors.push(FieldError::new(
                    path(table, i, keys.item.name()),
                    row_msg(
                        label,
                        i,
                        &format!("«{}» — послуга, її не відпускають зі складу", it.name),
                    ),
                ));
            } else if Some(it.id) == product.map(|p| p.id()) {
                errors.push(FieldError::new(
                    path(table, i, keys.item.name()),
                    row_msg(
                        label,
                        i,
                        "матеріал не може бути самим продуктом, на який його списують",
                    ),
                ));
            }
        }
        if !row.qty.is_positive() {
            errors.push(FieldError::new(
                path(table, i, keys.qty.name()),
                row_msg(label, i, "кількість має бути більшою за нуль"),
            ));
        }
        if let Some(r) = row.expense_item
            && let Some(e) = ctx.catalog_item_opt(&r.id())?
            && e.is_group
        {
            errors.push(FieldError::new(
                path(table, i, keys.expense_item.name()),
                row_msg(
                    label,
                    i,
                    &format!("«{}» — група статей витрат, оберіть статтю", e.name),
                ),
            ));
        }
    }
    Ok(())
}

/// What a requisition or a backflush issues, from the warehouse to the cost address and the
/// division, for the header's product and the order. `expense` is the account and values of a
/// requisition's cost address (the organization's analytics types; a backflush has 23 and no
/// values). The division, product and article that the issue gives take precedence over these
/// values; the division is the one the document gives for the side, over its address.
pub(crate) struct Issue<'a> {
    pub warehouse: Ref<Warehouse>,
    /// Where the issue goes: the account and the values of the organization's analytics types (a
    /// requisition's address; 23 without values for a backflush).
    pub expense: CostAddress,
    pub division: Option<Ref<Division>>,
    pub header_product: Option<Ref<Item>>,
    pub order: Option<Ref<ProductionOrder>>,
    pub content: &'a str,
}

/// Costing requests for the materials of a requisition or a backflush: Дт `account`
/// [expense item, division, product] Кт the material's stock account (201/22/25/26 …) at cost.
pub(crate) fn issue_requests(
    ctx: &PostingCtx<'_>,
    doc: &Document,
    lines: &[MaterialLine],
    keys: MaterialKeys,
    issue: &Issue<'_>,
    set: &mut MovementSet,
) -> Result<()> {
    let chart = ctx.chart()?;
    // п. 198.5 «а», «б» ПКУ: materials issued into the production of a product whose card says its
    // supply is exempt (or not an object of VAT) start to be used in an untaxed supply on the date
    // of the issue, the primary document that names the product (абз. 9). The compensating
    // liabilities are charged on their written-off cost (the purchase price, п. 189.1, not the cost
    // of the product) at the rate of the material card, Dt 949 Ct 641 through the conditional
    // supply of the core. Materials whose input VAT was compensated at the purchase, or that were
    // bought without VAT, charge nothing (`engine::vat::compensated`).
    let untaxed = UntaxedIssue::new(ctx, doc)?;
    let mut parts = engine::vat::compensated::DocParts::new(
        doc,
        lines.iter().filter_map(|r| r.item.map(|i| i.id())),
    );
    for (i, row) in lines.iter().enumerate() {
        let Some(material_ref) = row.item else {
            return Err(Error::field(
                keys.item.name(),
                "Не заповнено поле «Матеріал»",
            ));
        };
        let Some(material) = item(ctx, Some(material_ref))? else {
            return Err(Error::validation(
                "Матеріал не знайдено в довіднику «Номенклатура»",
            ));
        };
        let qty = row.qty;
        let product = if issue.expense.account.code() == acc::OVERHEADS.code() {
            None
        } else {
            row.product.or(issue.header_product)
        };
        let expense_item = match row.expense_item {
            Some(e) => Some(e),
            None => default_expense_item(
                ctx,
                &doc.org,
                doc.date,
                issue.expense.account.code(),
                &material,
                product,
            )?,
        };
        let credit = stock_account(ctx, &doc.org, &material, doc.date)?;
        let values = Analytics::of([
            (ExpenseItem::CODE, expense_item.map(|i| i.id())),
            (Division::CODE, issue.division.map(|i| i.id())),
            (Item::CODE, product.map(|i| i.id())),
        ])?
        .over(&issue.expense.analytics);
        let mut request = CostingRequest::of_stock(
            issue.warehouse,
            material_ref,
            qty,
            issue.expense.account.clone(),
        )
        .dr_analytics(&chart, &values)
        .cr_account(&credit)
        .content(issue.content.to_string())
        // The row's line in the materials cost table.
        .line(engine::document::cost_columns::cost_line(
            lines.len(),
            i,
            0,
        )?);
        if let Some(mark) = untaxed.mark(ctx, doc.date, product.map(|p| p.id()), &material)? {
            request = request.with(&parts.mark(ctx, &material_ref.id(), qty, mark)?);
        }
        set.cost(request);
        set.movement(
            IssueRecord {
                division: issue.division,
                product,
                order: issue.order,
                item: Some(material_ref),
                qty,
            }
            .receipt(),
        );
    }
    Ok(())
}

/// The п. 198.5 ПКУ compensating liabilities of an issue of materials into the production of an
/// untaxed product ([`issue_requests`]). If the organization is a VAT payer on the date, this holds
/// the core's rule of an untaxed supply ([`engine::vat::compensated::UntaxedSupply`]).
struct UntaxedIssue {
    supply: Option<engine::vat::compensated::UntaxedSupply>,
}

impl UntaxedIssue {
    fn new(ctx: &PostingCtx<'_>, doc: &Document) -> Result<Self> {
        let supply = if ctx.is_vat_payer(&doc.org, doc.date)? {
            Some(engine::vat::compensated::UntaxedSupply::new(ctx)?)
        } else {
            None
        };
        Ok(UntaxedIssue { supply })
    }

    /// The mark of a material issued for `product` when the product card says its supply is exempt
    /// («б») or not an object of VAT («а»): the rate of the material card (the basic rate of the
    /// date when blank, `engine::vat::item_rate`); `None` otherwise. If the law takes the product's
    /// benefit (the code on its card) out of п. 198.5 ПКУ on the date of the issue (the defence
    /// goods of пп. 4 і 5 п. 32 підрозд. 2 розд. XX, п. 197.11 ПКУ, …), its materials charge
    /// nothing. An issue has no contract, so the exclusion that applies only to a state contract of
    /// the defence procurement (пп. 4 і 5 п. 32 before 26.12.2025) does not apply to it.
    fn mark(
        &self,
        ctx: &PostingCtx<'_>,
        date: Date,
        product: Option<Id>,
        material: &CatalogItem,
    ) -> Result<Option<engine::vat::conditional::Mark>> {
        let (Some(supply), Some(product)) = (&self.supply, product) else {
            return Ok(None);
        };
        // The rate of the product card by the shared rule (`engine::vat::item_rate`): a card
        // without a rate is taxed at the basic rate on the date, so its materials charge nothing.
        let rates = engine::vat::VatRates::on(ctx, date)?;
        let product_rate =
            engine::vat::item_rate_of(ctx, engine::typed::Ref::new(product), &rates)?;
        supply.mark(
            ctx,
            date,
            Some(product_rate),
            None,
            engine::typed::Ref::new(product),
            engine::typed::Ref::new(material.id),
        )
    }
}

/// The default division of a new document: the policy's division, otherwise the organization's only
/// main division.
///
/// The organization's divisions are read as a bounded page: the whole catalog of the organization
/// or an error.
pub(crate) fn default_division(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    date: Date,
) -> Result<Option<Ref<Division>>> {
    let policy = crate::model::policy::production_policy(ctx, org, date)?;
    if let Some(d) = policy.default_division {
        return Ok(Some(d));
    }
    let mut main: Vec<CatalogItem> = Vec::new();
    for d in ctx.catalog_items_page(Division::CODE, Some(org))? {
        if divisions::kind_of(&d)? == DivisionKind::Main {
            main.push(d);
        }
    }
    Ok(match main.as_slice() {
        [only] => Some(Ref::new(only.id)),
        _ => None,
    })
}

/// The seeded expense item `production_materials`: the article of zero-amount output entries
/// and of the waste and by-products.
pub(crate) fn materials_article(ctx: &dyn PostingReads) -> Result<Ref<ExpenseItem>> {
    articles::required_item(ctx, code::PRODUCTION_MATERIALS).map(Ref::new)
}

/// A receipt in the stock register (a batch of the document).
pub(crate) fn stock_receipt(
    wh: Ref<Warehouse>,
    item: Ref<Item>,
    batch: Id,
    qty: Qty,
    amount: Amount,
) -> RegMovement {
    StockMove::typed(1, Some(wh), Some(item))
        .batch(batch)
        .qty(qty)
        .amount(amount)
        .movement()
}

/// The specification of a product for a document: the given one (the row's `bom`), else the
/// product's default specification on the document date.
pub(crate) fn spec_of(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    product: Ref<Item>,
    bom: Option<Ref<prod_bom::Bom>>,
) -> Result<Option<Spec>> {
    if let Some(b) = bom
        && let Some(item) = ctx.catalog_item_opt(&b.id())?
    {
        return Ok(Some(Spec::of(&item)?));
    }
    prod_bom::spec_for(ctx, &doc.org, product, doc.date)
}
