//! «Специфікація (норми витрат)» `production.bom`: materials and returnable waste per `qtyBase`
//! units of a product, semi-finished product or service. It is used to fill requisitions and the
//! output backflush, to propose the planned materials cost, and in the report «Витрати матеріалів
//! проти норм».
//!
//! Rules: one default specification per product and date; no duplicate materials; a material is
//! never the product itself, either directly or through a chain of semi-finished products (checked
//! by a depth-first search over the default specifications).

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use engine::core_catalogs::ItemKind;
use engine::kinds::{Division, ExpenseItem, Item, Organization};
use engine::prelude::*;
use engine::typed::{
    CardDraft, CatalogFields, CatalogInvariants, DocFields, FieldSet, Kind, Ref, TypedRow,
};
use kernel::Exact;

use crate::model::fields;

engine::catalog_kind!(
    /// «Специфікація (норми витрат)».
    pub Bom = "production.bom"
);
engine::typed_catalog!(Bom => BomData);

/// Code of the catalog.
pub const BOM: &str = Bom::CODE;

/// The table «Матеріали» of a specification (an array in `data`).
pub const MATERIALS: &str = "materials";
const MATERIALS_LABEL: &str = "Матеріали";
/// The table «Зворотні відходи» of a specification.
pub const WASTE: &str = "waste";
const WASTE_LABEL: &str = "Зворотні відходи";

/// The card of a specification (`prod_bom.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct BomData {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(key,
        label = "Продукт",
        summary,
        hint = "Готова продукція, напівфабрикат або послуга",
        meta = product_choices
    )]
    pub product: Ref<Item>,
    #[field(
        label = "На кількість продукту",
        default_value(json!("1")),
        hint = "Норми таблиці «Матеріали» задано на цю кількість продукту"
    )]
    pub qty_base: Qty,
    #[field(label = "Підрозділ", meta = fields::division_choices)]
    pub division: Option<Ref<Division>>,
    #[field(label = "Діє з")]
    pub valid_from: Option<NaiveDate>,
    #[field(
        label = "Основна специфікація",
        default_value(json!(true)),
        hint = "Її беруть для заповнення вимог і випуску; на дату — лише одна основна специфікація продукту"
    )]
    pub is_default: bool,
    #[field(label = "Коментар", ctor = text)]
    pub comment: Option<String>,
}

/// The product of a specification: a product, a semi or a service (the text of `validate`).
fn product_choices(f: FieldMeta) -> FieldMeta {
    f.choice(fields::not_group_item()).choice(
        ChoiceParam::values(
            engine::core_catalogs::ItemData::F.kind.name(),
            &fields::OUTPUT_KINDS.iter().map(|k| k.code()).collect::<Vec<_>>(),
        )
        .message(
            "«{value}» — не продукція: специфікацію складають для готової продукції, напівфабрикату або послуги (вид номенклатури)",
        ),
    )
}

/// A row of «Матеріали»: the norm of a material per `qtyBase` units of the product.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct BomMaterialRow {
    #[field(label = "Матеріал", meta = material_choices)]
    pub item: Ref<Item>,
    #[field(label = "Норма")]
    pub qty: Qty,
    #[field(
        label = "Стаття калькуляції",
        hint = "Порожньо — «Матеріали, передані у виробництво», для напівфабрикатів — «Напівфабрикати власного виробництва»",
        meta = fields::article_choices
    )]
    pub expense_item: Option<Ref<ExpenseItem>>,
}

/// A material of a specification: not a group, not a service.
fn material_choices(f: FieldMeta) -> FieldMeta {
    f.choice(fields::not_group_item()).choice(fields::kind_not(
        ItemKind::Service,
        "«{value}» — послуга, її не відпускають зі складу",
    ))
}

/// A row of «Зворотні відходи»: the returnable waste per `qtyBase` units of the product at the
/// price of its possible use.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct BomWasteRow {
    #[field(label = "Відходи", meta = fields::waste_item_soft)]
    pub item: Ref<Item>,
    #[field(label = "Кількість")]
    pub qty: Qty,
    #[field(label = "Ціна можливого використання")]
    pub price: Price,
}

/// A specification row of a material.
#[derive(Debug, Clone, PartialEq)]
pub struct BomMaterial {
    pub item: Ref<Item>,
    pub qty: Qty,
    pub expense_item: Option<Ref<ExpenseItem>>,
}

/// A returnable waste row of a specification.
#[derive(Debug, Clone, PartialEq)]
pub struct BomWaste {
    pub item: Ref<Item>,
    pub qty: Qty,
    pub price: Price,
}

/// A specification read from the catalog.
#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub id: Id,
    pub name: String,
    pub product: Ref<Item>,
    pub qty_base: Qty,
    pub division: Option<Ref<Division>>,
    pub valid_from: Option<Date>,
    pub is_default: bool,
    pub materials: Vec<BomMaterial>,
    pub waste: Vec<BomWaste>,
}

/// The rows of a table of a card (the objects of the array `data.<table>`).
fn rows(data: &Row, table: &str) -> Vec<Row> {
    data.get(table)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_object().cloned())
        .collect()
}

/// The rows of a table of a card as drafts; a malformed value is an error (as the getters were).
fn draft_rows<R: FieldSet>(data: &Row, table: &str) -> Result<Vec<R::Draft>> {
    rows(data, table)
        .iter()
        .map(|r| R::read_draft(r).strict())
        .collect()
}

impl Spec {
    pub fn of(item: &CatalogItem) -> Result<Spec> {
        let d = &item.data;
        let f = BomData::F;
        let card = BomData::read_draft(d).strict()?;
        let mut materials = Vec::new();
        for r in draft_rows::<BomMaterialRow>(d, MATERIALS)? {
            if let Some(i) = r.item {
                materials.push(BomMaterial {
                    item: i,
                    // saturate: a blank field of a draft counts as zero, as in the form and in the
                    // recalculation
                    qty: r.qty.unwrap_or(Qty::ZERO),
                    expense_item: r.expense_item,
                });
            }
        }
        let mut waste = Vec::new();
        for r in draft_rows::<BomWasteRow>(d, WASTE)? {
            if let Some(i) = r.item {
                waste.push(BomWaste {
                    item: i,
                    // saturate: a blank field of a draft counts as zero, as in the form and in the
                    // recalculation
                    qty: r.qty.unwrap_or(Qty::ZERO),
                    // saturate: a blank field of a draft counts as zero, as in the form and in the
                    // recalculation
                    price: r.price.unwrap_or(Price::ZERO),
                });
            }
        }
        Ok(Spec {
            id: item.id,
            name: item.name.clone(),
            product: d.read_req(f.product)?,
            // saturate: a blank base quantity of a specification is 1 (the default of the field)
            qty_base: card.qty_base.unwrap_or(Qty::from_int(1)),
            division: card.division,
            valid_from: card.valid_from,
            is_default: card.is_default == Some(true),
            materials,
            waste,
        })
    }

    /// Norm of every material for an output quantity: `norm × qty / qtyBase`, rounded to the
    /// precision of a quantity (0,001).
    pub fn norms_for(&self, qty: Qty) -> Vec<(BomMaterial, Qty)> {
        self.materials
            .iter()
            .map(|m| (m.clone(), scale(m.qty, qty, self.qty_base)))
            .collect()
    }
}

/// `norm × qty / base` at quantity precision.
pub fn scale(norm: Qty, qty: Qty, base: Qty) -> Qty {
    (Exact::from(norm) * Exact::from(qty))
        .checked_div(Exact::from(base))
        // saturate: the base quantity is positive (the card check rejects any other), so the
        // division does not fail
        .map_or(Qty::ZERO, Exact::to_qty)
}

/// Every specification of an organization (not marked for deletion).
pub fn all_specs(ctx: &dyn engine::PostingReads, org: &Id) -> Result<Vec<Spec>> {
    let mut out = Vec::new();
    for item in ctx.catalog_items(BOM, Some(org))? {
        if item.is_group || item.deletion_mark {
            continue;
        }
        // The error names a card that cannot be read; it is never left out, or the norms, cycles
        // and expected yields would come from the other specifications only.
        out.push(Spec::of(&item)?);
    }
    Ok(out)
}

/// The specification of a product on a date: among the specifications valid on the date (no
/// `validFrom` or `validFrom ≤ date`) the default one wins, then the latest.
///
/// Reads the organization's specifications of the product through the owner index (the product owns
/// its specifications).
pub fn spec_for(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    product: Ref<Item>,
    date: Date,
) -> Result<Option<Spec>> {
    let mut specs = Vec::new();
    for item in ctx.catalog_items_of_owner(BOM, &product.id())? {
        if item.org != Some(*org) {
            continue;
        }
        // The error names a card that cannot be read; otherwise another specification of the
        // product would silently be taken in its place.
        specs.push(Spec::of(&item)?);
    }
    Ok(pick(specs, product, date))
}

fn pick(specs: Vec<Spec>, product: Ref<Item>, date: Date) -> Option<Spec> {
    specs
        .into_iter()
        .filter(|s| s.product == product && s.valid_from.is_none_or(|d| d <= date))
        .max_by_key(|s| (s.is_default, s.valid_from, s.id))
}

/// Path of a row field of the catalog item.
fn path(table: &str, i: usize, field: &str) -> String {
    format!("data.{table}[{i}].{field}")
}

/// Path of a field of the card.
fn data_path(field: &str) -> String {
    format!("data.{field}")
}

fn row_msg(label: &str, i: usize, msg: &str) -> String {
    format!("{label}, рядок {}: {msg}", i + 1)
}

/// The catalog type.
pub struct BomCatalog;

impl CatalogType for BomCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        CatalogTypeMeta::of(BOM, "Специфікація (норми витрат)", "Специфікації")
            .owner(BomData::F.product.name(), &[Item::CODE])
            .org_scoped()
            .data_of::<BomData>()
            .table(TableMeta::new(
                MATERIALS,
                MATERIALS_LABEL,
                BomMaterialRow::field_metas(),
            ))
            .table(TableMeta::new(
                WASTE,
                WASTE_LABEL,
                BomWasteRow::field_metas(),
            ))
    }

    fn fill(&self, _r: &dyn PostingReads, item: &mut CatalogItem) -> Result<()> {
        let f = BomData::F;
        if !item.is_group && !item.data.contains_key(f.is_default.name()) {
            item.data.write(f.is_default, true);
        }
        Ok(())
    }
}

/// The invariants of «Специфікація» (`engine::typed::CatalogInvariants`): a production product, a
/// positive base quantity, the materials (stock items, each listed once, never the product itself)
/// and the waste, one default specification per product and date, no cycle through semi-finished
/// products.
impl CatalogInvariants for Bom {
    type Reading = CardDraft<Bom>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let item = &card.item;
        if item.is_group {
            return Ok(());
        }
        card.strict_problems()?;
        let d = &item.data;
        let f = BomData::F;
        let card = &card.data;
        let product = card.product;
        if let Some(p) = product
            && let Some(it) = ctx.catalog_item_opt(&p.id())?
        {
            let kind = ItemKind::of(&it)?;
            if it.catalog_type != Item::CODE || it.is_group {
                errors.push(FieldError::new(
                    data_path(f.product.name()),
                    "Оберіть продукт з довідника «Номенклатура»",
                ));
            } else if !fields::OUTPUT_KINDS.contains(&kind) {
                errors.push(FieldError::new(
                    data_path(f.product.name()),
                    format!(
                        "«{}» — не продукція: специфікацію складають для готової продукції, напівфабрикату або послуги (вид номенклатури)",
                        it.name
                    ),
                ));
            }
        }
        if card.qty_base.is_some_and(|q| !q.is_positive()) {
            errors.push(FieldError::new(
                data_path(f.qty_base.name()),
                "Кількість продукту, на яку задано норми, має бути більшою за нуль",
            ));
        }
        let m = BomMaterialRow::F;
        let mut seen: HashSet<Ref<Item>> = HashSet::new();
        for (i, r) in draft_rows::<BomMaterialRow>(d, MATERIALS)?
            .iter()
            .enumerate()
        {
            let label = MATERIALS_LABEL;
            if let Some(material) = r.item {
                if Some(material) == product {
                    errors.push(FieldError::new(
                        path(MATERIALS, i, m.item.name()),
                        row_msg(
                            label,
                            i,
                            "матеріал не може бути самим продуктом специфікації",
                        ),
                    ));
                } else if !seen.insert(material) {
                    errors.push(FieldError::new(
                        path(MATERIALS, i, m.item.name()),
                        row_msg(label, i, "матеріал уже є в специфікації — об'єднайте рядки"),
                    ));
                } else if let Some(it) = ctx.catalog_item_opt(&material.id())?
                    && it.catalog_type == Item::CODE
                    && !ItemKind::of(&it)?.is_stock()
                {
                    errors.push(FieldError::new(
                        path(MATERIALS, i, m.item.name()),
                        row_msg(
                            label,
                            i,
                            &format!("«{}» — послуга, її не відпускають зі складу", it.name),
                        ),
                    ));
                }
            }
            if !r.qty.is_some_and(|v| v.is_positive()) {
                errors.push(FieldError::new(
                    path(MATERIALS, i, m.qty.name()),
                    row_msg(label, i, "норма має бути більшою за нуль"),
                ));
            }
        }
        let w = BomWasteRow::F;
        for (i, r) in draft_rows::<BomWasteRow>(d, WASTE)?.iter().enumerate() {
            if !r.qty.is_some_and(|v| v.is_positive()) {
                errors.push(FieldError::new(
                    path(WASTE, i, w.qty.name()),
                    row_msg(WASTE_LABEL, i, "кількість має бути більшою за нуль"),
                ));
            }
            if r.price.is_some_and(|p| p.is_negative()) {
                errors.push(FieldError::new(
                    path(WASTE, i, w.price.name()),
                    row_msg(WASTE_LABEL, i, "ціна не може бути від'ємною"),
                ));
            }
        }
        if let (Some(p), Some(org)) = (product, item.org) {
            let others: Vec<Spec> = all_specs(ctx, &org)?
                .into_iter()
                .filter(|s| s.id != item.id)
                .collect();
            if card.is_default == Some(true) {
                let from = card.valid_from;
                if let Some(dup) = others
                    .iter()
                    .find(|s| s.product == p && s.is_default && s.valid_from == from)
                {
                    errors.push(FieldError::new(
                        data_path(f.is_default.name()),
                        format!(
                            "Продукт уже має основну специфікацію «{}» з тією самою датою початку дії. Зніміть позначку «Основна» або вкажіть іншу дату «Діє з»",
                            dup.name
                        ),
                    ));
                }
            }
            if errors.is_empty()
                && let Ok(this) = Spec::of(item)
                && let Some(chain) = cycle(&others, &this)
            {
                let names = ctx.names();
                let text: Vec<String> = chain.iter().map(|id| names.get(&id.to_string())).collect();
                errors.push(FieldError::new(
                    data_path(MATERIALS),
                    format!(
                        "Специфікація утворює цикл: {}. Продукт не може входити до власної специфікації через напівфабрикати",
                        text.join(" → ")
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// A cycle «product → … → product» through the default specifications (the edited one replaces
/// its stored version): the chain of items, or `None`.
pub fn cycle(others: &[Spec], this: &Spec) -> Option<Vec<Ref<Item>>> {
    let mut graph: HashMap<Ref<Item>, Vec<Ref<Item>>> = HashMap::new();
    for s in others.iter().filter(|s| s.is_default) {
        if s.product == this.product {
            continue;
        }
        graph
            .entry(s.product)
            .or_default()
            .extend(s.materials.iter().map(|m| m.item));
    }
    graph.insert(
        this.product,
        this.materials.iter().map(|m| m.item).collect(),
    );
    let mut path = vec![this.product];
    let mut visited = HashSet::new();
    dfs(&graph, this.product, this.product, &mut path, &mut visited).then_some(path)
}

fn dfs(
    graph: &HashMap<Ref<Item>, Vec<Ref<Item>>>,
    node: Ref<Item>,
    target: Ref<Item>,
    path: &mut Vec<Ref<Item>>,
    visited: &mut HashSet<Ref<Item>>,
) -> bool {
    for next in graph.get(&node).into_iter().flatten() {
        if *next == target {
            path.push(*next);
            return true;
        }
        if visited.insert(*next) {
            path.push(*next);
            if dfs(graph, *next, target, path, visited) {
                return true;
            }
            path.pop();
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item() -> Ref<Item> {
        Ref::new(Id::new())
    }

    fn spec(product: Ref<Item>, materials: &[Ref<Item>]) -> Spec {
        Spec {
            id: Id::new(),
            name: "s".into(),
            product,
            qty_base: Qty::from_int(1),
            division: None,
            valid_from: None,
            is_default: true,
            materials: materials
                .iter()
                .map(|m| BomMaterial {
                    item: *m,
                    qty: Qty::from_int(1),
                    expense_item: None,
                })
                .collect(),
            waste: vec![],
        }
    }

    #[test]
    fn cycles_through_semis_are_found() {
        let (a, b, c, steel) = (item(), item(), item(), item());
        // A ← B ← C, and now C wants A, closing the cycle A → B → C → A.
        let others = vec![spec(a, &[b]), spec(b, &[c, steel])];
        let chain = cycle(&others, &spec(c, &[a])).expect("cycle");
        assert_eq!(chain, vec![c, a, b, c]);
        assert!(cycle(&others, &spec(c, &[steel])).is_none());
        // A non-default specification does not take part.
        let mut b2 = spec(b, &[c]);
        b2.is_default = false;
        assert!(cycle(&[spec(a, &[steel]), b2], &spec(c, &[a])).is_none());
    }

    #[test]
    fn norms_scale_to_the_output() {
        let flour = item();
        let mut s = spec(item(), &[flour]);
        s.qty_base = Qty::from_int(100);
        s.materials[0].qty = "52.5".parse().unwrap();
        // 52,5 kg per 100 loaves → 600 loaves need 315 kg
        assert_eq!(s.norms_for(Qty::from_int(600))[0].1, Qty::from_int(315));
        assert_eq!(
            scale(Qty::from_int(1), Qty::from_int(1), Qty::from_int(3)),
            "0.333".parse().unwrap()
        );
        assert_eq!(
            scale(Qty::from_int(1), Qty::from_int(1), Qty::ZERO),
            Qty::ZERO
        );
    }

    #[test]
    fn the_default_and_latest_specification_wins() {
        let p = item();
        let mut old = spec(p, &[]);
        old.valid_from = Some("2026-01-01".parse().unwrap());
        let mut new = spec(p, &[]);
        new.valid_from = Some("2026-11-01".parse().unwrap());
        let mut alt = spec(p, &[]);
        alt.is_default = false;
        alt.valid_from = Some("2026-12-01".parse().unwrap());
        let date = "2026-11-15".parse().unwrap();
        let got = pick(vec![old.clone(), new.clone(), alt.clone()], p, date).unwrap();
        assert_eq!(got.id, new.id);
        let got = pick(
            vec![old.clone(), alt.clone()],
            p,
            "2026-12-15".parse().unwrap(),
        )
        .unwrap();
        assert_eq!(got.id, old.id);
        assert!(pick(vec![new], p, "2026-10-01".parse().unwrap()).is_none());
    }
}
