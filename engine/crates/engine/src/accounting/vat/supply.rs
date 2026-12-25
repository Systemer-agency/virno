//! The core's view of a supply document. A module reads the totals of another module's supply
//! document (a sale, a purchase, a return, a disposal of assets) through this core structure, never
//! by the keys of that module's totals. These are the `Document.totals` that every such document
//! has (`total` with VAT, and `vat`), in the currency of its contract.

use kernel::{Amount, CurAmount, Currency};

use crate::document::Document;
use crate::error::Result;
use crate::typed::{DocFields, FieldSet};

/// The totals that every supply document has: the amount with VAT and the VAT (zero if absent, like
/// the totals of a document without rows).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SupplyTotalsView {
    #[field(label = "Сума з ПДВ", default)]
    pub total: Amount,
    #[field(label = "ПДВ", default)]
    pub vat: Amount,
}

impl SupplyTotalsView {
    /// The totals of `doc` (a malformed value is an error, as the posting reads it).
    pub fn of(doc: &Document) -> Result<Self> {
        Self::read(&doc.totals)
    }
}

/// The totals of a supply document in the currency of its contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SupplyTotals {
    /// The amount with VAT.
    pub total: CurAmount,
    pub vat: CurAmount,
}

/// The totals of the supply document `doc` in `currency`, the currency of its contract (a document
/// under a foreign-currency contract has its amounts in that currency).
pub fn supply_totals(doc: &Document, currency: Currency) -> Result<SupplyTotals> {
    let v = SupplyTotalsView::of(doc)?;
    Ok(SupplyTotals {
        total: CurAmount::new(v.total, currency),
        vat: CurAmount::new(v.vat, currency),
    })
}

// ---------------------------------------------------------------------------------------------
// Supply lines: the core port `SupplyLines`.
// ---------------------------------------------------------------------------------------------

use crate::accounting::catalogs::{ItemData, ItemKind};
use crate::accounting::chart::acc::Item;
use crate::fields::Fields;
use crate::platform::app::{
    BuildView, ByDocType, Contribution, Many, ModuleBuilder, Point, TypedDocDecl, by_doc_type_of,
    verify_doc_types,
};
use crate::platform::declare::Findings;
use crate::platform::typed::TypedDocument;
use crate::typed::{Kind, TypedRow};
use kernel::values::unit_codes::{CodedUnit, UnitCodes};
use kernel::{Exact, Id, Price, Qty};

/// What the line of the primary document says about the quantity it supplies.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LineChange {
    /// A supply (a sale, a disposal, the checks of a day): the quantity and the price supplied.
    Supply,
    /// A change in the quantity of an earlier supply (a return, a change in the volume of
    /// services): [`SupplyLine::qty`] is the changed quantity, [`SupplyLine::net_price`] is the
    /// price of the change. The tax invoice it adjusts keeps its own price (п. 23 Порядку № 1307:
    /// the row with «−» at the price of the tax invoice).
    Quantity,
    /// A change in the price of an earlier supply: [`SupplyLine::qty`] is the quantity whose price
    /// changed, [`SupplyLine::net_price`] the change in the unit price without VAT, and
    /// [`SupplyLine::weight`] the change in the amount with VAT (zero if the row did not change).
    Price,
}

/// One line of a supply of goods or services as the tax invoice states it (п. 201.1 «е», «є», «і»
/// ПКУ; Порядок № 1307 п. 16, графи 3–12). The primary document of the supply gives it to the VAT
/// module through [`SupplyLines`], so a tax invoice is never drawn up for the goods of another
/// document (the sale of a fixed asset as «Цукор білий»).
#[derive(Debug, Clone, PartialEq)]
pub struct SupplyLine {
    /// The table of the primary document and the index of the row the line comes from.
    pub table: String,
    pub row: usize,
    /// The item of the catalog «Номенклатура», when the line has one (a fixed asset has none).
    pub item: Option<Id>,
    /// Графа 3: the description (nomenclature) of the goods or services.
    pub description: String,
    /// Графа 4: the УКТ ЗЕД code of the goods or the ДКПП code of the service (blank if unknown).
    pub code: String,
    /// The item is a service: never the export of goods (type 07).
    pub service: bool,
    /// Графа 5: the unit (a catalog item «Одиниці виміру»).
    pub unit: Option<Id>,
    /// Графа 6: the quantity (see [`LineChange`] for a change; zero if there is none).
    pub qty: Qty,
    /// Графа 7: the price of the unit without VAT in hryvnias, when the line states it.
    pub net_price: Option<Price>,
    /// The line's amount with VAT in the document currency, unrounded (for a foreign-currency
    /// document with prices without VAT, the amount before the VAT is rounded in that currency). It
    /// sets the share of the `vat_events` event that the line takes.
    pub weight: Exact,
    /// Графа 8: the code of the rate (`engine::vat::VAT_RATES`).
    pub rate: String,
    /// The VIN codes or IMEI of the units (пп. «е» п. 201.1 ПКУ).
    pub unit_codes: UnitCodes,
    /// The codes of the units taken back the same day whose sale this document does not hold (sold
    /// by another Z-report of the day). Blank everywhere but in a retail day.
    pub returned_codes: UnitCodes,
    /// The accountant confirmed the non-standard codes of the units.
    pub unit_codes_confirmed: bool,
    /// What the line says about the quantity.
    pub change: LineChange,
    /// The line is supplied free of charge (a service of a sale marked «Безоплатно»): the tax
    /// invoice states its quantity at a zero price (Порядок № 1307 п. 15: one tax invoice at the
    /// actual price, which is zero, and one of type 15 on the excess).
    pub free: bool,
    /// The day of the supply that the line belongs to, when it is not the date of the document: the
    /// receipts of the earlier day of a shift that crosses midnight, or the day of the sale that a
    /// return of an earlier day adjusts.
    pub date: Option<kernel::Date>,
    /// The line's VAT when the document fixes it (the lines of a retail day,
    /// `engine::vat::daily_invoice::day_invoice_lines`). The tax invoice takes it unchanged, so its
    /// VAT equals the VAT the document booked, to the kopeck.
    pub vat: Option<Amount>,
}

/// The units that stayed sold over the lines of a retail day (`unit_codes`, `returned_codes` of
/// each): a unit sold, taken back and sold again counts by its sales less its returns; a return may
/// name a phone by one of its IMEI. In the order of the lines, each once.
pub fn units_of_day<'a>(
    lines: impl IntoIterator<Item = (&'a UnitCodes, &'a UnitCodes)>,
) -> UnitCodes {
    let mut left: Vec<(CodedUnit, i64)> = Vec::new();
    for (sold, returned) in lines {
        for (units, by) in [(sold, 1), (returned, -1)] {
            for u in units.iter() {
                match left.iter_mut().find(|(x, _)| x.shares_code(u)) {
                    Some((x, n)) => {
                        *n += by;
                        // A return before its sale may have named one IMEI of several.
                        if u.codes().len() > x.codes().len() {
                            *x = u.clone();
                        }
                    }
                    None => left.push((u.clone(), by)),
                }
            }
        }
    }
    UnitCodes::distinct(left.into_iter().filter(|(_, n)| *n > 0).map(|(u, _)| u))
}

/// A core port: the supply lines of a document type that writes the events `SHIPMENT`, `RETURN` or
/// `PRICE_INCREASE` of `vat_events`. The trait has no default: the type's module implements it on
/// its marker and declares it with [`TypedDocDecl::supply_lines`]. The VAT module reads the lines
/// through [`supply_lines`] and never from another module's tables.
pub trait SupplyLines: TypedDocument {
    /// The supply lines of `doc`, without the rows that are not an object of VAT (ст. 196, п. 201.1
    /// ПКУ).
    fn supply_lines(
        ctx: &dyn crate::posting::BoundedReads,
        doc: &Document,
    ) -> Result<Vec<SupplyLine>>;
}

/// The function that returns a document type's supply lines ([`SupplyLines::supply_lines`]).
pub type SupplyLinesFn =
    fn(&dyn crate::posting::BoundedReads, &Document) -> Result<Vec<SupplyLine>>;

/// The extension point for supply lines (`Many`): one function per document type. A type declares
/// it only together with its seller capabilities ([`SellerCap`], [`TypedDocDecl::supply_lines`]),
/// so a seller that writes VAT events without its supply lines does not compile
/// (`engine::caps::Seller`).
pub struct SupplyLinesOf;

// surface: the supply lines of the seller's documents, contributed only by
// TypedDocDecl::supply_lines (K: SupplyLines); a seller's type without them does not compile
impl Point for SupplyLinesOf {
    type Item = ByDocType<SupplyLinesFn>;
    type Arity = Many;
    const NAME: &'static str = "supply_lines";

    fn verify(items: &[Contribution<Self::Item>], view: &BuildView<'_>, out: &mut Findings) {
        verify_doc_types(Self::NAME, items, view, out);
    }
}

/// A capability of the seller a type declares with the lines of its supply
/// ([`TypedDocDecl::supply_lines`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SellerCap {
    /// The organization sells (`Cap::VatSide` of the customer): a sale, a customer return, a sale
    /// adjustment, consignment goods, a retail Z-report, a delivery handover, the sale of assets
    /// (п. 187.1, 192.1 ПКУ).
    Sells,
    /// A disposal of non-current assets (`Cap::AssetDisposal`, п. 188.1 ПКУ): the sale of an
    /// asset, the return of an object of a finance lease (пп. «а» пп. 14.1.191 ПКУ).
    DisposesOfAssets,
}

impl SellerCap {
    fn cap(self) -> crate::accounting::caps::Cap {
        use crate::accounting::caps::{Cap, Seller, VatSide};
        match self {
            SellerCap::Sells => Cap::VatSide(VatSide::CUSTOMER),
            SellerCap::DisposesOfAssets => Cap::AssetDisposal(Seller(())),
        }
    }
}

/// Adds the capability to the metadata of the registered type `code`.
fn declare_cap(
    app: &mut crate::platform::app::AppBuilder,
    code: &str,
    cap: crate::accounting::caps::Cap,
) {
    if let Some(entry) = app.documents.get_mut(code) {
        let cap = cap.capability();
        if !entry.meta.capabilities.contains(&cap) {
            entry.meta.capabilities.push(cap);
        }
    }
}

impl<K: SupplyLines> TypedDocDecl<'_, K> {
    /// Makes the type a seller with `caps` that gives its supply lines to the tax invoices
    /// ([`SupplyLines`]). This is the only way to declare a seller capability.
    // surface: a typed document gives its supply lines to the tax invoices; this is declared only
    // on a marker that implements SupplyLines, with the seller capabilities it declares (the only
    // way to declare them)
    pub fn supply_lines(self, caps: &[SellerCap]) -> Self {
        for c in caps {
            declare_cap(self.app, K::CODE, c.cap());
        }
        let id = self.app.current_id();
        let lines: SupplyLinesFn = K::supply_lines;
        ModuleBuilder::new(self.app, id).contribute::<SupplyLinesOf>(ByDocType::of::<K>(lines));
        self
    }
}

impl<K: crate::typed::TypedDocument> TypedDocDecl<'_, K> {
    /// Makes the type a seller's invoice for payment (`Cap::InvoiceForPayment` and `Cap::VatSide`
    /// of the customer). An offer to pay supplies nothing and writes no VAT events, so it has no
    /// supply lines; the rate of its lines follows the status of the organization, as in a sale.
    // surface: the seller capabilities are declared only by verbs, and DocumentTypeMeta::capability
    // cannot name them. A seller's invoice for payment (InvoiceForPayment + VatSide of the
    // customer) supplies nothing and gives no lines.
    pub fn seller_invoice_for_payment(self) -> Self {
        use crate::accounting::caps::{Cap, VatSide};
        declare_cap(self.app, K::CODE, Cap::InvoiceForPayment);
        declare_cap(self.app, K::CODE, Cap::VatSide(VatSide::CUSTOMER));
        self
    }
}

/// Whether the document type is a seller ([`SellerCap::Sells`]).
pub fn sells(app: &crate::platform::app::App, doc_type: &str) -> bool {
    app.document_has(doc_type, SellerCap::Sells.cap())
}

/// Whether the document type is a disposal of non-current assets ([`SellerCap::DisposesOfAssets`]).
pub fn disposes_of_assets(app: &crate::platform::app::App, doc_type: &str) -> bool {
    app.document_has(doc_type, SellerCap::DisposesOfAssets.cap())
}

/// The supply lines of `doc` as its module gives them; `None` if the type gives none (an invoice
/// for payment, a type of the buyer).
pub fn supply_lines(
    app: &crate::platform::app::App,
    ctx: &dyn crate::posting::BoundedReads,
    doc: &Document,
) -> Option<Result<Vec<SupplyLine>>> {
    let c = by_doc_type_of(app.contributions::<SupplyLinesOf>(), &doc.doc_type)?;
    Some(c.run(|f| (f.item())(ctx, doc)))
}

/// Whether the type `doc_type` gives its supply lines.
pub fn has_supply_lines(app: &crate::platform::app::App, doc_type: &str) -> bool {
    by_doc_type_of(app.contributions::<SupplyLinesOf>(), doc_type).is_some()
}

/// An item's code for a tax invoice row: the УКТЗЕД code of goods, otherwise the ДКПП code of
/// services (п. 16 Порядку № 1307: «код товару згідно з УКТ ЗЕД / код послуги згідно з ДКПП»).
pub fn item_code(item: &crate::catalog::CatalogItem) -> Result<String> {
    let f = ItemData::F;
    for code in [item.data.read(f.uktzed)?, item.data.read(f.dkpp)?]
        .into_iter()
        .flatten()
    {
        let code = code.trim();
        if !code.is_empty() {
            return Ok(code.to_string());
        }
    }
    Ok(String::new())
}

/// The VAT rate of an item, by the one rule that every module follows: the rate of its card
/// (`ItemData::vat_rate`, the options [`super::ITEM_VAT_RATES`]). A card without one gets the basic
/// rate of `rates`, the version of the list in force on the date of the operation (пп. «а»
/// п. 193.1, п. 194.1 ПКУ: «за основною ставкою»; a legal parameter with its date, not 20 % in the
/// code). A stored code that is not a rate means a damaged card: it is an error naming the card,
/// never the basic rate and never «без ПДВ». A row of a document with its own rate entered keeps
/// it: the caller reads this only for a row without one.
pub fn item_rate(
    item: &crate::catalog::CatalogItem,
    rates: &super::VatRates,
) -> Result<super::VatRate> {
    match card_rate(item)? {
        Some(rate) => Ok(rate),
        None => rates.standard(),
    }
}

/// The rate entered on the card of an item (`None` if blank), read strictly: a stored code that is
/// not a rate is an error naming the card. It is only for a caller whose rate for a blank card is
/// not the item's: a tax invoice built for an event takes the rate of the event
/// ([`super::payment::row_rate`]). Every other caller takes [`item_rate`].
pub fn card_rate(item: &crate::catalog::CatalogItem) -> Result<Option<super::VatRate>> {
    use crate::typed::TypedRow;
    item.data.read(ItemData::F.vat_rate).map_err(|e| {
        crate::error::Error::internal(format!(
            "у картці номенклатури «{}» некоректна ставка ПДВ ({e}). Виправте картку або відновіть базу з резервної копії",
            item.name
        ))
    })
}

/// [`item_rate`] of the item `item` read from the database. A reference that is not an item card
/// (none in the database, or a card of another catalog) does not have its own rate and gets the
/// basic rate of `rates`. The checks of the row reject such a reference with their own message, and
/// the recalculation of a draft does not stop on it.
pub fn item_rate_of(
    ctx: &dyn crate::posting::BoundedReads,
    item: crate::typed::Ref<crate::kinds::Item>,
    rates: &super::VatRates,
) -> Result<super::VatRate> {
    use crate::typed::Kind;
    match ctx
        .catalog_item_opt(&item.id())?
        .filter(|c| c.catalog_type == crate::kinds::Item::CODE)
    {
        Some(card) => item_rate(&card, rates),
        None => rates.standard(),
    }
}

/// The УКТЗЕД code of a fixed asset for the tax invoice of its sale or return (from its card, «Код
/// УКТ ЗЕД»; if blank it is unknown, and the tax invoice warns).
pub fn asset_code(card: &crate::catalog::CatalogItem) -> Result<String> {
    Ok(
        match card
            .data
            .read(crate::accounting::assets::FixedAssetData::F.uktzed)?
        {
            Some(code) => code.trim().to_string(),
            None => String::new(),
        },
    )
}

/// The unit codes of a row (`unitCodes`); blank means none.
fn unit_codes_of(row: &crate::fields::Row) -> Result<UnitCodes> {
    match row.get("unitCodes") {
        None | Some(serde_json::Value::Null) => Ok(UnitCodes::EMPTY),
        Some(serde_json::Value::String(s)) if s.trim().is_empty() => Ok(UnitCodes::EMPTY),
        Some(v) => serde_json::from_value(v.clone())
            .map_err(|e| crate::error::Error::business(format!("Коди одиниць рядка: {e}"))),
    }
}

/// The item row fields that the port reads in the tables of the trade and consignment documents.
/// Each of those tables uses the same names (as [`SupplyTotalsView`] does for the totals), and the
/// core reads the fields through this structure, never by keys (`no_string_fields`).
#[derive(DocFields, Debug, Clone, PartialEq)]
struct ItemRowView {
    #[field(label = "Номенклатура")]
    pub item: Option<crate::typed::Ref<crate::kinds::Item>>,
    #[field(label = "Кількість", default)]
    pub qty: Qty,
    /// The quantity before an adjustment after the supply (zero if there is none).
    #[field(label = "Кількість до", default)]
    pub qty_before: Qty,
    /// The price as the document states it: with or without VAT.
    #[field(label = "Ціна", default)]
    pub price: Price,
    /// The amount with VAT of the row (of its change, for an adjustment).
    #[field(label = "Сума з ПДВ", default)]
    pub total: Amount,
    #[field(label = "ПДВ", default)]
    pub vat: Amount,
    /// A row supplied free of charge.
    #[field(label = "Безоплатно", default)]
    pub free_of_charge: bool,
    /// The accountant confirmed the non-standard codes of the units.
    #[field(label = "Нестандартні коди підтверджено", default)]
    pub unit_codes_confirmed: bool,
}

/// The header field of a document of a supply the port reads: its contract.
#[derive(DocFields, Debug, Clone, PartialEq)]
struct SupplyHeaderView {
    #[field(label = "Договір")]
    pub contract: Option<crate::typed::Ref<crate::kinds::Contract>>,
}

/// The price of a unit without VAT of a row of `net` for `qty`: the price the document states when
/// it is one without VAT — its product is the net (0,125 кг × 218,37 = 27,30), — else the net per
/// unit (a price with VAT, a discount), which of a small quantity is not the price of the document
/// (27,30 / 0,125 = 218,40).
pub fn net_unit_price(price: Price, qty: Qty, net: Amount) -> Option<Price> {
    if !price.is_zero() && qty * price == net {
        return Some(price);
    }
    net.unit_price(qty)
}

/// The supply lines of the item rows in the tables `tables` of a document (all its tables if
/// `tables` is empty): each row with an `item` of the catalog «Номенклатура», with its `qty`,
/// `price`, `amount`, `vat`, `total` and `vatRate`, as in the sales, returns and transfers of trade
/// and consignment. A row without a rate whose item has none bears the basic rate on the date of
/// the document (пп. «а» п. 193.1 ПКУ). A row whose `qtyBefore` differs from `qty` is a
/// [`LineChange::Quantity`] of the difference.
pub fn item_lines(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &Document,
    tables: &[&str],
) -> Result<Vec<SupplyLine>> {
    let foreign = match SupplyHeaderView::read(&doc.header)?.contract {
        Some(c) => crate::accounting::fx::foreign_currency(ctx, &c.id())?.is_some(),
        None => false,
    };
    let rates = super::VatRates::on(ctx, doc.date)?;
    let standard = rates.standard()?.code();
    let mut out = Vec::new();
    for (table, rows) in &doc.tables {
        if !tables.is_empty() && !tables.contains(&table.as_str()) {
            continue;
        }
        for (i, r) in rows.iter().enumerate() {
            // A row that is not an object of VAT never enters a tax invoice (ст. 196, п. 201.1
            // ПКУ): its supply is no first event either.
            let rate_label =
                ctx.app()
                    .doc_field_label(&doc.doc_type, Some(table), super::LINE_RATE);
            if r.text_of(super::LINE_RATE, &rate_label)? == super::VAT_NOT_OBJECT {
                continue;
            }
            let view = ItemRowView::read(r)?;
            let Some(item_id) = view.item else {
                continue;
            };
            let Some(item) = ctx.catalog_item_opt(&item_id.id())? else {
                continue;
            };
            if item.catalog_type != Item::CODE {
                continue;
            }
            let qty = view.qty;
            // A row of an adjustment after the supply keeps the quantity before it (`qtyBefore`): a
            // change of the volume shows the change of the quantity (графа 7 of the РК), and a
            // change of the price shows the quantity whose price changed (графа 10).
            let before = view.qty_before;
            let (changed, change) = if before.is_positive() && before != qty {
                ((before - qty).abs(), LineChange::Quantity)
            } else {
                (qty, LineChange::Supply)
            };
            // The weight and the rate of the row: one rule with the VAT of a payment for the
            // document (`engine::vat::payment`).
            let rate = super::payment::row_rate(r, &item, standard)?;
            // The weight of a row in a foreign-currency document with prices without VAT is its
            // amount with VAT before the VAT is rounded in the currency. A row supplied free of
            // charge (`freeOfCharge`) weighs nothing: it takes no part of the event, and its tax
            // invoice states it at the zero price.
            let free = view.free_of_charge;
            let weight = if free {
                Exact::ZERO
            } else {
                Exact::new(super::payment::row_weight(
                    r,
                    rates.percent_of(&rate).filter(|_| foreign),
                )?)
            };
            // A row of a supply (not of an adjustment of one), with its total and VAT, gives the
            // price of supply without VAT; the prices of a foreign-currency document are not those
            // of the tax invoice (графа 7 — у гривнях, п. 201.1 «є» ПКУ).
            let (total, row_vat) = (view.total, view.vat);
            let net_price =
                (!foreign && !before.is_positive() && qty.is_positive() && total.is_positive())
                    .then(|| net_unit_price(view.price, qty, total - row_vat))
                    .flatten();
            out.push(SupplyLine {
                table: table.clone(),
                row: i,
                item: Some(item.id),
                description: item.name.clone(),
                code: item_code(&item)?,
                service: item.data.read(ItemData::F.kind)? == Some(ItemKind::Service),
                unit: item.data.read(ItemData::F.unit)?.map(|u| u.id()),
                qty: if changed.is_positive() {
                    changed
                } else {
                    Qty::ZERO
                },
                net_price,
                weight,
                rate,
                unit_codes: unit_codes_of(r)?,
                returned_codes: UnitCodes::EMPTY,
                unit_codes_confirmed: view.unit_codes_confirmed,
                change,
                free,
                date: None,
                vat: None,
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::vat::VatRate;
    use crate::catalog::CatalogItem;

    fn item(rate: &str) -> CatalogItem {
        use crate::accounting::testing::StoredFields;
        // The stored text of the card as it is, a damaged code too.
        let mut item = CatalogItem::new("item", "Цукор");
        item.code = "1".into();
        item.data
            .store(ItemData::F.vat_rate, serde_json::Value::String(rate.into()));
        item
    }

    /// A card gives its rate, a blank card the basic rate on the date, and a damaged stored rate an
    /// error naming the card, not the basic rate (the card stores the code as text, so reading it
    /// must reject a bad one).
    #[test]
    fn the_rate_of_a_card_is_read_strictly() {
        let rates = crate::accounting::testing::vat_rates_on(kernel::date!(2026, 1, 1));
        assert_eq!(item_rate(&item("7"), &rates).ok(), Some(VatRate::Seven));
        assert_eq!(
            item_rate(&item("EXEMPT"), &rates).ok(),
            Some(VatRate::Exempt)
        );
        assert_eq!(item_rate(&item(""), &rates).ok(), Some(VatRate::Twenty));
        let err = item_rate(&item("сім"), &rates).expect_err("a damaged rate");
        assert!(err.to_string().contains("«сім»"), "{err}");
        assert!(err.to_string().contains("«Цукор»"), "{err}");
    }
}
