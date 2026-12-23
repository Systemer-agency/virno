//! Columns 6–9 of table 2 of Д4 (J0299326): the volumes of the purchases used in the exempt
//! supplies of a period. [`super::j0200126`] takes them for the VAT not paid because of the benefit
//! (column 4, розд. V-1 п. 3 Порядку № 21).

use std::collections::BTreeMap;

use engine::core_catalogs::{Item, ItemData, ItemKind};
use engine::prelude::*;
use engine::typed::{AnyDocRef, Ref, TypedRow};

use crate::domain::rows::sums_by_rate;
use crate::invoices::documents::INCOMING;
use crate::invoices::documents::rows::{InvoiceRow, ROWS};
use crate::vat_return::domain::lines::{L5, L5_1};
use crate::vat_return::queries::declaration;

/// The volumes (without VAT) of the purchases used in the exempt supplies of a period, that is,
/// columns 6–9 of table 2 of Д4 (the form's footnotes): at 20 / 7 / 14 % with liabilities under
/// п. 198.5, 199.1 ПКУ (columns 6, 7, 9), and exempt and at the zero rate (column 8).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct ExemptPurchases {
    pub(super) rate20: Amount,
    pub(super) rate7: Amount,
    pub(super) rate14: Amount,
    pub(super) exempt_or_zero: Amount,
}

impl ExemptPurchases {
    pub(super) fn sum(&self) -> Amount {
        self.rate20 + self.rate7 + self.rate14 + self.exempt_or_zero
    }

    /// Returns the share `base` / `total` of every volume, to the kopeck. When several benefits
    /// share the purchases, each gets its part in proportion to column 5 (unverified).
    pub(super) fn share(&self, base: Amount, total: Amount) -> ExemptPurchases {
        let part = |a: Amount| {
            if total.is_zero() {
                Amount::ZERO
            } else {
                kernel::Exact::new(a.decimal() * base.decimal() / total.decimal())
                    .round(kernel::Rounding::Kopeck)
            }
        };
        ExemptPurchases {
            rate20: part(self.rate20),
            rate7: part(self.rate7),
            rate14: part(self.rate14),
            exempt_or_zero: part(self.exempt_or_zero),
        }
    }

    pub(super) fn minus(&self, o: ExemptPurchases) -> ExemptPurchases {
        ExemptPurchases {
            rate20: self.rate20 - o.rate20,
            rate7: self.rate7 - o.rate7,
            rate14: self.rate14 - o.rate14,
            exempt_or_zero: self.exempt_or_zero - o.exempt_or_zero,
        }
    }

    fn plus(&mut self, o: ExemptPurchases) {
        self.rate20 += o.rate20;
        self.rate7 += o.rate7;
        self.rate14 += o.rate14;
        self.exempt_or_zero += o.exempt_or_zero;
    }

    fn add(&mut self, rate: &str, base: Amount) {
        match rate {
            "20" => self.rate20 += base,
            "7" => self.rate7 += base,
            "14" => self.rate14 += base,
            _ => self.exempt_or_zero += base,
        }
    }
}

/// The purchases used in the exempt supplies of `period` (columns 6–9 of table 2 of Д4). Footnote
/// *** of the Д4 form (наказ № 21 у ред. наказу № 400; ЗІР 101.24 № 42244) says «У графах 6 - 9
/// відображаються обсяги операцій з придбання товарів/послуг, які придбані у поточному та
/// попередніх звітних (податкових) періодах, які у поточному звітному (податковому) періоді
/// використані в пільгових операціях», so what counts is the period of the use, not of the
/// purchase:
///
/// * the liabilities that an exempt use charges when it happens (the `EXEMPT_USE` events of the
///   consolidated tax invoice of type 09, and in databases of an earlier release also `CONDITIONAL`
///   events with reason type 09): goods bought with the credit and sold exempt or given to a
///   charity, and non-current assets, пп. «б» п. 198.5 ПКУ. Their base counts, by rate. The event
///   of a purchase marked «Лише у звільнених від оподаткування операціях» is not the use: its
///   liabilities are charged on the date of the purchase (абз. 8 п. 198.5), and the purchase is
///   taken below. Nor is the event of an issue of materials into the production of an exempt
///   product (materials bought with the credit, абз. 9 п. 198.5): those are used with the products,
///   like the marked ones below;
/// * the purchases marked «Лише у звільнених від оподаткування операціях» on an incoming tax
///   invoice. Goods ([`ItemKind::Goods`]) count when written off to an exempt supply
///   ([`used_marked_goods`]). Raw materials and semis, and materials bought with the credit and
///   issued into an exempt product, count in the month the products made of them are supplied
///   exempt ([`used_marked_materials`]: «а не в момент передачі сировини у виробництво»). Services
///   count in the month of the purchase, which is the month they are consumed in. Low-value items
///   also count in the month of the purchase (taken as the month they are put into use,
///   unverified). All rates count; exempt and zero-rate purchases go into column 8;
/// * goods bought from a VAT payer exempt or at the zero rate without the mark (such a purchase
///   bears no credit, so no mark is needed) and written off to an exempt supply go into column 8
///   ([`bought_exempt_from_payers`]): Порядок № 21 розд. V-1 п. 3 names «обсяги операцій з
///   придбання товарів/послуг, необоротних активів, які звільнені від оподаткування та/або
///   оподатковуються за ставкою 0 відсотків, які використані в операціях, звільнених від
///   оподаткування» without requiring a mark, and leaves out only the purchases «у осіб, які не
///   зареєстровані як платники податку»;
/// * the liabilities of a partial use (ст. 199, п. 199.1): the exempt part of their base, by the
///   share of exempt supplies in the untaxed supplies of the period (р. 5.1 / р. 5; unverified).
pub(super) fn exempt_purchases(
    ctx: &ReadCtx<'_>,
    org: &Id,
    span: &engine::tax_profile::VatReturnPeriod,
) -> Result<ExemptPurchases> {
    use crate::invoices::queries::first_event::{SpecialKind, load_special};
    let mut out = ExemptPurchases::default();
    let figures = declaration::span_figures(ctx, org, span)?;
    let (untaxed, exempt) = (figures.exact(&L5).0, figures.exact(&L5_1).0);
    // The raw materials (and the semis) bought for the exempt supplies or issued into the
    // production of an exempt product: through the end of the period and before it.
    let (mut materials, mut materials_before) =
        (ExemptPurchases::default(), ExemptPurchases::default());
    let production = ctx.port::<dyn engine::ports::ProductMaterials>();
    // The recorder of an event `EXEMPT_USE`: a marked purchase (its liabilities at the purchase,
    // not the use), an issue of materials into production or another use.
    let mut recorders: BTreeMap<Id, Recorder> = BTreeMap::new();
    for e in load_special(ctx, org, kernel::dates::OPEN_START, span.to())? {
        let base = e.gross - e.vat;
        let within = e.moment.date >= span.from();
        match e.kind {
            SpecialKind::ExemptUse => {
                let recorder = match recorders.get(&e.recorder) {
                    Some(r) => *r,
                    None => {
                        let r = match ctx.document_opt(&e.recorder)? {
                            Some(d) if d.doc_type == INCOMING => Recorder::MarkedPurchase,
                            Some(d)
                                if production
                                    .as_ref()
                                    .is_some_and(|p| p.issues_materials(&d.doc_type)) =>
                            {
                                Recorder::Production
                            }
                            Some(_) | None => Recorder::Use,
                        };
                        recorders.insert(e.recorder, r);
                        r
                    }
                };
                match recorder {
                    Recorder::MarkedPurchase => {}
                    // Materials bought with the credit and issued into the production of an exempt
                    // product are used «в тому звітному періоді, коли відбулося пільгове постачання
                    // виготовленої з неї продукції, а не в момент передачі сировини у виробництво».
                    // So they join the materials bought for the exempt supplies, by the date of the
                    // issue; the liabilities of п. 198.5 ПКУ stay at the issue.
                    Recorder::Production => {
                        if declared_rate(e.rate) {
                            materials.add(e.rate, base);
                            if !within {
                                materials_before.add(e.rate, base);
                            }
                        }
                    }
                    Recorder::Use if within => out.add(e.rate, base),
                    Recorder::Use => {}
                }
            }
            SpecialKind::PartialUse if within && !untaxed.is_zero() => out.add(
                e.rate,
                kernel::Exact::new(base.decimal() * exempt.decimal() / untaxed.decimal())
                    .round(kernel::Rounding::Kopeck),
            ),
            SpecialKind::PartialUse
            | SpecialKind::MinBase
            | SpecialKind::Conditional
            | SpecialKind::NotObjectUse
            | SpecialKind::AssetLiquidation => {}
        }
    }
    let mut pools: BTreeMap<Id, ExemptPurchases> = BTreeMap::new();
    let mut kinds: BTreeMap<Id, Bought> = BTreeMap::new();
    for doc in marked_purchases(ctx, org, span.to())? {
        let within = doc.date >= span.from();
        let mut other: Vec<Row> = Vec::new();
        for row in doc.rows(ROWS) {
            let bought = match row.read(InvoiceRow::F.item)?.map(|r| r.id()) {
                Some(item) => match kinds.get(&item) {
                    Some(b) => *b,
                    None => {
                        let b = match ctx.catalog_item_opt(&item)? {
                            // A card without a kind is goods (`ItemKind::of`).
                            Some(i) => match i.data.read(ItemData::F.kind)? {
                                None | Some(ItemKind::Goods) => Bought::Goods(item),
                                Some(ItemKind::Material | ItemKind::Semi) => Bought::Materials,
                                Some(
                                    ItemKind::LowValue | ItemKind::Product | ItemKind::Service,
                                ) => Bought::Other,
                            },
                            None => Bought::Other,
                        };
                        kinds.insert(item, b);
                        b
                    }
                },
                None => Bought::Other,
            };
            match bought {
                Bought::Goods(item) => {
                    let pool = pools.entry(item).or_default();
                    for (rate, sums) in sums_by_rate(std::slice::from_ref(row))? {
                        pool.add(&rate, sums.base);
                    }
                }
                Bought::Materials => {
                    for (rate, sums) in sums_by_rate(std::slice::from_ref(row))? {
                        if declared_rate(&rate) {
                            materials.add(&rate, sums.base);
                            if !within {
                                materials_before.add(&rate, sums.base);
                            }
                        }
                    }
                }
                Bought::Other if within => other.push(row.clone()),
                Bought::Other => {}
            }
        }
        for (rate, sums) in sums_by_rate(&other)? {
            if declared_rate(&rate) {
                out.add(&rate, sums.base);
            }
        }
    }
    // The goods of the marked purchases and those bought exempt from a payer are traced to the
    // exempt supplies of the period. With neither marked goods nor exempt supplies (line 5.1) there
    // is nothing to trace, and the walk over the purchases of the organization is not read.
    if !pools.is_empty() || !exempt.is_zero() {
        let goods = engine::vat::compensated::Compensated::of(
            crate::invoices::queries::compensating::compensated_goods(ctx, org, span.to(), None)?,
        );
        let mut costs = Costs::new();
        for (item, pool) in &pools {
            out.plus(used_marked_goods(
                ctx,
                org,
                span,
                &Ref::new(*item),
                pool,
                &goods,
                &mut costs,
            )?);
        }
        if !exempt.is_zero() {
            out.exempt_or_zero += bought_exempt_from_payers(ctx, org, span, &goods, &mut costs)?;
        }
    }
    if !materials.sum().is_zero() {
        out.plus(used_marked_materials(
            ctx,
            org,
            span,
            &materials,
            &materials_before,
        )?);
    }
    Ok(out)
}

/// The document of an event `EXEMPT_USE` for the columns 6–9 ([`exempt_purchases`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Recorder {
    /// A purchase marked «Лише у звільнених від оподаткування операціях»: its liabilities are
    /// charged at the purchase (абз. 8 п. 198.5 ПКУ), the purchase itself is taken by its rows.
    MarkedPurchase,
    /// An issue of materials into the production of an exempt product (the port
    /// `engine::ports::ProductMaterials`): used with the products supplied exempt.
    Production,
    /// Any other use in an exempt supply (a sale, a free transfer): used in the period of the
    /// event.
    Use,
}

/// How a row of a marked purchase counts for columns 6–9: as goods of an item (written off to
/// exempt supplies as they are), as raw materials or semis (used in the products supplied exempt),
/// or as anything else (services and low-value items), taken in the month of the purchase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bought {
    Goods(Id),
    Materials,
    Other,
}

/// Whether a purchase rate goes into columns 6–9: a taxed rate into 6, 7 or 9, the exempt and zero
/// rates into 8. The zero rate always names its kind (`0_export`, `0_domestic`).
fn declared_rate(rate: &str) -> bool {
    engine::vat::is_taxed(rate)
        || matches!(
            engine::vat::VatRate::parse(rate),
            Some(
                engine::vat::VatRate::Exempt
                    | engine::vat::VatRate::ZeroExport
                    | engine::vat::VatRate::ZeroDomestic
            )
        )
}

/// Returns how much of the raw materials (and semis) was used in the exempt supplies of `period`.
/// These are the materials bought on marked incoming tax invoices, or bought with the credit and
/// issued into the production of an exempt product (`through`: through the end of `period`;
/// `before`: before it). Materials are «використані в пільгових операціях із постачання» in the
/// month the products made of them are supplied exempt, «а не в момент передачі сировини у
/// виробництво». They count at the purchase cost of the materials in those products: the material
/// articles of their planned cost (`engine::ports::ProductMaterials`), not the whole cost (salary
/// is not a purchase). Materials bought this way are used first: the amount used through a date is
/// `min(the materials in the products supplied exempt, the materials bought)`, and the period takes
/// its growth, split by the rates of the purchases in proportion. A material sold as it is (a row
/// of a sale) counts too if the item has a planned cost. Without the production module nothing
/// counts as used.
fn used_marked_materials(
    ctx: &ReadCtx<'_>,
    org: &Id,
    span: &engine::tax_profile::VatReturnPeriod,
    through: &ExemptPurchases,
    before: &ExemptPurchases,
) -> Result<ExemptPurchases> {
    use engine::stock::register::StockRecord;
    use engine::vat::conditional::{ConditionalTarget, Use, mark_of};
    let Some(port) = ctx.port::<dyn engine::ports::ProductMaterials>() else {
        return Ok(ExemptPurchases::default());
    };
    let (mut in_before, mut in_through) = (Amount::ZERO, Amount::ZERO);
    for r in ctx.costing_requests(org, None, None, None)? {
        if r.moment.date > span.to() {
            break;
        }
        if r.request.register != StockRecord::CODE {
            continue;
        }
        if mark_of(&r.request)?.map(|m| m.target) != Some(ConditionalTarget::Use(Use::Exempt)) {
            continue;
        }
        // 500 шт. × 30,00 (сировина в плановій собівартості) = 15 000,00
        let item = engine::typed::Ref::new(r.request.item);
        let m = port.materials_cost(ctx, org, item, r.request.qty, r.moment.date)?;
        if r.moment.date < span.from() {
            in_before += m;
        }
        in_through += m;
    }
    let used = |pool: &ExemptPurchases, used: Amount| {
        let bought = pool.sum();
        pool.share(used.min_of(bought).max_of(Amount::ZERO), bought)
    };
    Ok(used(through, in_through).minus(used(before, in_before)))
}

/// The posted incoming tax invoices marked «Лише у звільнених від оподаткування операціях» dated
/// up to `to`.
fn marked_purchases(ctx: &ReadCtx<'_>, org: &Id, to: Date) -> Result<Vec<Document>> {
    let mut marked = Vec::new();
    for d in ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![INCOMING.into()]),
        to: Some(to),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })? {
        if crate::invoices::queries::compensating::usage_of(&d)?
            == Some(crate::model::codes::CreditUsage::Exempt)
        {
            marked.push(d);
        }
    }
    Ok(marked)
}

/// Returns the part of the marked purchases of `item` used in the exempt supplies of `period`
/// (`pool`: volumes without VAT by rate, through the end of the period). It is the cost (the
/// purchase price, with the write-down a write-off carries) of the item written off to an exempt
/// supply (a sale at the rate «Звільнено», a free transfer to a charity: the costing requests
/// marked with the use «б» of п. 198.5 ПКУ), to the extent that goods bought with the compensated
/// credit cover it. It uses the same walk as the liabilities of the use
/// ([`engine::vat::compensated`]: those goods go first, and the part is stored in the mark). For an
/// item taxed by its card, the rest of such a write-off charges the liabilities at the use, and
/// [`exempt_purchases`] takes that event. Splits the result by the rates of the purchases in
/// proportion (several rates of one item: unverified).
fn used_marked_goods(
    ctx: &ReadCtx<'_>,
    org: &Id,
    span: &engine::tax_profile::VatReturnPeriod,
    item: &Ref<Item>,
    pool: &ExemptPurchases,
    goods: &engine::vat::compensated::Compensated,
    costs: &mut Costs,
) -> Result<ExemptPurchases> {
    use engine::stock::register::StockRecord;
    use engine::vat::conditional::Use;
    let mut covered = Amount::ZERO;
    for u in goods.uses(ctx, org, *item, span.to(), None)? {
        if u.moment.date < span.from()
            || u.use_ != Use::Exempt
            || u.register != StockRecord::CODE
            || !u.compensated.is_positive()
        {
            continue;
        }
        // A request that costing valued at nothing (no stock left to issue) wrote nothing off.
        let Some(cost) = costs.of(ctx, &u.recorder, u.line_no)? else {
            continue;
        };
        // 21 000,00 × 500 / 700 = 15 000,00
        covered += u.compensated.min_of(u.qty).share_of(u.qty, cost);
    }
    Ok(pool.share(covered, pool.sum()))
}

/// The cost written off by each row of the use documents (the purchase price, with the write-down a
/// write-off carries), read once per document.
struct Costs(BTreeMap<Id, BTreeMap<i64, Amount>>);

impl Costs {
    fn new() -> Self {
        Costs(BTreeMap::new())
    }

    /// The cost written off by row `line_no` of `recorder`; `None` if nothing was written off.
    fn of(&mut self, ctx: &ReadCtx<'_>, recorder: &Id, line_no: i64) -> Result<Option<Amount>> {
        use engine::stock::COSTING;
        use engine::stock::register::StockRecord;
        let by_line = match self.0.entry(*recorder) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => {
                let mut by_line: BTreeMap<i64, Amount> = BTreeMap::new();
                for m in ctx.recorder_movements(recorder)? {
                    if m.register == StockRecord::CODE && m.sign < 0 && m.source == COSTING {
                        *by_line.entry(m.line_no).or_insert(Amount::ZERO) +=
                            m.row.amount(StockRecord::F.amount.name())?
                                + engine::vat::min_base::carried_writedown(m.attrs.as_ref())?;
                    }
                }
                e.insert(by_line)
            }
        };
        Ok(by_line.get(&line_no).copied())
    }
}

/// Returns the goods bought from a VAT payer exempt or at the zero rate and written off to the
/// exempt supplies of `period`: the volume that column 8 of table 2 of Д4 gets beyond the marked
/// purchases (Порядок № 21 розд. V-1 п. 3, ред. наказу № 400, read: V прид. 0 % is «обсяги операцій
/// з придбання товарів/послуг, необоротних активів, які звільнені від оподаткування та/або
/// оподатковуються за ставкою 0 відсотків, які використані в операціях, звільнених від
/// оподаткування»; «Обсяги операцій з придбання … у осіб, які не зареєстровані як платники податку
/// … не враховуються у такому розрахунку»).
///
/// The marked purchases cover the `compensated` part of an exempt use, which [`used_marked_goods`]
/// takes. The rest is valued at the cost written off (the purchase price of the goods):
/// * for an item taxed by its card, the rest is the part covered by goods bought without VAT
///   (`without_vat`, [`engine::vat::compensated`]: the seller is not a VAT payer, or the purchase
///   is exempt, at the zero rate or not an object of VAT), as the walk of the liabilities stores
///   it. Of that part, column 8 takes the share that goods bought from a VAT payer exempt or at the
///   zero rate make up among the goods of the item bought without VAT;
/// * for an item exempt by its card (the use charges nothing and stores no parts), it is the whole
///   rest. Of that, column 8 takes the share of goods bought from a VAT payer exempt or at the zero
///   rate among all receipts of the item.
///
/// Both shares are taken through the end of the period ([`exempt_from_payers_share`]). Under
/// average cost the stock does not record which purchase a write-off consumed, so the part is
/// proportional (for an item bought without VAT from both payers and non-payers this is
/// provisional, the same rule as in the walk of the uses). Only goods are covered: raw materials
/// and services bought this way are not traced to an exempt supply.
fn bought_exempt_from_payers(
    ctx: &ReadCtx<'_>,
    org: &Id,
    span: &engine::tax_profile::VatReturnPeriod,
    goods: &engine::vat::compensated::Compensated,
    costs: &mut Costs,
) -> Result<Amount> {
    use engine::stock::register::StockRecord;
    use engine::vat::conditional::{ConditionalTarget, Use, mark_of};
    // The items written off to an exempt supply in the period.
    let mut items: std::collections::BTreeSet<Id> = std::collections::BTreeSet::new();
    for r in ctx.costing_requests(org, None, None, None)? {
        if r.moment.date > span.to() {
            break;
        }
        if r.moment.date < span.from() || r.request.register != StockRecord::CODE {
            continue;
        }
        if mark_of(&r.request)?.map(|m| m.target) == Some(ConditionalTarget::Use(Use::Exempt)) {
            items.insert(r.request.item);
        }
    }
    let mut total = Amount::ZERO;
    for item in &items {
        // Sums the cost of the write-offs that the marked purchases do not cover. For an item taxed
        // by its card, it is the part covered by goods bought without VAT (the walk of the
        // liabilities stores it). For an item exempt by its card (no liabilities, no walk), it is
        // the rest of the write-off, which came from the purchases of the item.
        let (mut from_without_vat, mut from_purchases) = (Amount::ZERO, Amount::ZERO);
        for u in goods.uses(ctx, org, engine::typed::Ref::new(*item), span.to(), None)? {
            if u.moment.date < span.from()
                || u.use_ != Use::Exempt
                || u.register != StockRecord::CODE
            {
                continue;
            }
            let free = if u.taxed {
                u.without_vat.min_of(u.qty)
            } else {
                (u.qty - u.compensated.min_of(u.qty)).max_of(Qty::ZERO)
            };
            if !free.is_positive() {
                continue;
            }
            let Some(cost) = costs.of(ctx, &u.recorder, u.line_no)? else {
                continue;
            };
            // 70 000,00 × 1 000 / 1 000 = 70 000,00
            let part = free.share_of(u.qty, cost);
            if u.taxed {
                from_without_vat += part;
            } else {
                from_purchases += part;
            }
        }
        if !(from_without_vat.is_positive() || from_purchases.is_positive()) {
            continue;
        }
        let bought = exempt_from_payers_share(ctx, org, &Ref::new(*item), span.to())?;
        for (used, all) in [
            (from_without_vat, bought.without_vat),
            (from_purchases, bought.all),
        ] {
            if used.is_positive() && all.is_positive() {
                total += bought.payers.min_of(all).share_of(all, used);
            }
        }
    }
    Ok(total)
}

/// The goods of an item bought through a date ([`exempt_from_payers_share`]), quantities.
struct BoughtQty {
    /// From a VAT payer exempt or at the zero rate.
    payers: Qty,
    /// Without VAT at all ([`engine::vat::compensated::bought_without_vat`]).
    without_vat: Qty,
    /// Every receipt of the item into its own batch (a purchase, an opening balance, a surplus).
    all: Qty,
}

/// Returns three quantities of `item` bought up to and including `through`: the quantity bought
/// from a VAT payer exempt or at the zero rate, the quantity bought without VAT at all
/// ([`engine::vat::compensated::bought_without_vat`]) and the quantity received at all
/// ([`BoughtQty`]). A purchase counts as from a payer if the seller is a VAT payer on its date
/// ([`engine::vat::seller_vat_payer`]), the buyer is one too, and every VAT event it recorded has
/// an exempt or a zero rate and no VAT (not «не є об'єктом», not «продавець не є платником ПДВ»).
fn exempt_from_payers_share(
    ctx: &ReadCtx<'_>,
    org: &Id,
    item: &Ref<Item>,
    through: Date,
) -> Result<BoughtQty> {
    use engine::stock::register::StockRecord;
    let without_vat = engine::vat::compensated::bought_without_vat(ctx, org, *item, through)?
        .into_iter()
        .fold(Qty::ZERO, |acc, (_, q)| acc + q);
    let q = MovementQuery::new(StockRecord::CODE, *org)
        .filter(DimFilter::new().eq(StockRecord::F.item.name(), item))
        .through(MomentBound::end_of_day(through));
    let mut verdicts: BTreeMap<Id, bool> = BTreeMap::new();
    let (mut payers, mut all) = (Qty::ZERO, Qty::ZERO);
    for m in ctx.movements(&q)? {
        let own_batch = m
            .row
            .dim(StockRecord::F.batch.name())
            .is_some_and(|b| b == m.recorder_id.to_string());
        if m.sign < 0 || !own_batch {
            continue;
        }
        let payer = match verdicts.get(&m.recorder_id) {
            Some(v) => *v,
            None => {
                let v = exempt_from_payer(ctx, org, &AnyDocRef(m.recorder_id))?;
                verdicts.insert(m.recorder_id, v);
                v
            }
        };
        let qty = m.row.qty(StockRecord::F.qty.name())?;
        if qty.is_positive() {
            all += qty;
            if payer {
                payers += qty;
            }
        }
    }
    Ok(BoughtQty {
        payers,
        without_vat,
        all,
    })
}

/// Whether the document `id` is a purchase from a VAT payer exempt or at the zero rate
/// ([`exempt_from_payers_share`]).
fn exempt_from_payer(ctx: &ReadCtx<'_>, org: &Id, doc: &AnyDocRef) -> Result<bool> {
    let id = &doc.id();
    use engine::vat::VatRate;
    let Some(doc) = ctx.document_opt(id)? else {
        return Ok(false);
    };
    if engine::vat::seller_vat_payer(ctx, &doc, engine::settlements::Side::Supplier)? != Some(true)
        || !ctx.is_vat_payer(org, doc.date)?
    {
        return Ok(false);
    }
    let mut events = 0;
    for m in ctx.recorder_movements(id)? {
        if m.register != engine::vat::VAT_EVENTS {
            continue;
        }
        events += 1;
        let rate = m.attrs_as::<engine::vat::attrs::VatEventAttrs>()?.vat_rate;
        let untaxed = matches!(
            rate,
            Some(VatRate::Exempt | VatRate::ZeroExport | VatRate::ZeroDomestic)
        );
        if !untaxed
            || !m
                .row
                .amount(
                    engine::accounting::registers::vat_events::VatEventRecord::F
                        .vat_amount
                        .name(),
                )?
                .is_zero()
        {
            return Ok(false);
        }
    }
    Ok(events > 0)
}
