//! «Товарно-транспортна накладна» (`trade.transport_note`): the primary document of a carriage of
//! goods by road (Правила перевезень вантажів автомобільним транспортом, наказ Мінтрансу № 363,
//! п. 11.1) with the mandatory details of Закон № 2344-III «Про автомобільний транспорт» ст. 48
//! ч. 3 (from 01.10.2021, Закон № 1534-IX), and its print form «Товарно-транспортна накладна (форма
//! № 1-ТН)» in three copies (п. 11.3).
//!
//! It is entered «на підставі» a sale, taking the sale's consignee, contract and goods. It is a
//! separate document, not fields of the sale, because one sale may go by several vehicles, and the
//! carrier and the driver are not details of the sale in the books. It may also be entered «на
//! підставі» a return to the supplier: the organization carries the goods back as the consignor
//! (Правила № 363 п. 11.1, 11.3), and the supplier is the consignee.
//!
//! **No entries and no movements.** «Провести» only marks the note complete: a note without the
//! carrier (unless the vehicle is the organization's own), the driver and his licence, the
//! registration number of the vehicle and the points of loading and unloading is rejected (1001); a
//! draft is saved as it is.

pub mod model;

pub mod print {
    pub mod transport_note_1tn;
}

use engine::document::Phase;
use engine::meta::derived::DeriveScope;
use engine::prelude::*;
use engine::typed::{DocDraft, FromBasis, Ref, Remainder, Taken, TypedRow};

use super::codes::{SALES_INVOICE, SUPPLIER_RETURN, TRANSPORT_NOTE};
use super::common::GOODS;
use super::common::rows::LineDraft;
use super::sales_invoice::SalesInvoice;
use super::supplier_return::SupplierReturn;
use crate::extensions::item::TransportOnItem;
use crate::rules::TradeNotice;
use engine::notice::Notice;
pub use model::{
    TransportGoodsRow, TransportNote, TransportNoteHeader, TransportNoteTables, TransportNoteTotals,
};

const H: <TransportNoteHeader as engine::typed::FieldSet>::Ids = TransportNoteHeader::F;
const R: <TransportGoodsRow as engine::typed::FieldSet>::Ids = TransportGoodsRow::F;

/// Registers the document type.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // The places and the gross weight of a row: derived from its quantity and item.
    m.derive_rule(
        PLACES,
        engine::meta::derived::or_gone(|_: &engine::ReadCtx<'_>, s: &DeriveScope<'_>| {
            let Some(row) = s.row else {
                return Ok(None);
            };
            let Some(qty) = row.read(R.qty)? else {
                return Ok(None);
            };
            // Only a whole positive quantity gives the number of places (one unit per place).
            if !(qty.decimal().fract().is_zero() && qty.is_positive()) {
                return Ok(None);
            }
            Ok(qty_value(R.places, qty))
        }),
    );
    m.derive_rule(
        GROSS_WEIGHT,
        engine::meta::derived::or_undecided(|ctx: &engine::ReadCtx<'_>, s: &DeriveScope<'_>| {
            let Some(row) = s.row else {
                return Ok(None);
            };
            let (Some(qty), Some(item)) = (row.read(R.qty)?, row.read(R.item)?) else {
                return Ok(None);
            };
            let Some(w) = unit_weight(ctx, &item)? else {
                return Ok(None);
            };
            Ok(qty_value(
                R.gross_weight_kg,
                Qty::new(w.decimal() * qty.decimal()),
            ))
        }),
    );
    m.document(TransportNoteType)
        .typed::<TransportNote>()
        .based_on::<SalesInvoice>()
        .based_on::<SupplierReturn>();
}

/// The rule for a row's «Кількість місць»: the quantity, if it is whole.
pub const PLACES: &str = "trade.transportPlaces";
/// The rule for a row's «Маса брутто, кг»: the quantity × the unit mass on the item card.
pub const GROSS_WEIGHT: &str = "trade.transportGrossWeight";

/// A quantity as the value of the field `_f` of a row.
fn qty_value(
    _f: engine::typed::FieldId<Qty, TransportGoodsRow>,
    qty: Qty,
) -> Option<serde_json::Value> {
    Some(engine::typed::FieldValue::write_value(&qty))
}

/// Takes the goods of the sale: the consignee, the contract and the rows (quantity, price and
/// amount with VAT, the row's VAT).
impl FromBasis<SalesInvoice> for TransportNote {
    fn from_basis(
        basis: &DocDraft<SalesInvoice>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let b = &basis.header;
        fill_from(
            doc,
            (b.counterparty, b.contract),
            basis.tables.goods.iter(),
            format!(
                "Видаткова накладна № {} від {}",
                basis.doc.number,
                engine::format::date(basis.doc.date)
            ),
        );
        Ok(taken.whole())
    }
}

/// The goods returned to the supplier: the supplier is the consignee, the contract and the rows of
/// the return.
impl FromBasis<SupplierReturn> for TransportNote {
    fn from_basis(
        basis: &DocDraft<SupplierReturn>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let b = &basis.header;
        fill_from(
            doc,
            (b.counterparty, b.contract),
            basis.tables.goods.iter(),
            format!(
                "Накладна на повернення № {} від {}",
                basis.doc.number,
                engine::format::date(basis.doc.date)
            ),
        );
        Ok(taken.whole())
    }
}

/// Fills from the base document its consignee and contract, its rows (quantity, price with VAT,
/// VAT) and the accompanying document.
fn fill_from<'a, L: LineDraft + 'a>(
    doc: &mut Document,
    (counterparty, contract): (
        Option<Ref<engine::kinds::Counterparty>>,
        Option<Ref<engine::kinds::Contract>>,
    ),
    goods: impl Iterator<Item = &'a L>,
    accompanying: String,
) {
    if let Some(cp) = counterparty {
        doc.header.write(H.counterparty, cp);
    }
    if let Some(c) = contract {
        doc.header.write(H.contract, c);
    }
    let rows: Vec<Row> = goods
        .filter_map(|r| {
            let item = r.item()?;
            let line = r.line();
            let qty = line.qty?;
            let mut row = Row::new();
            row.write(R.item, item);
            row.write(R.qty, qty);
            if let Some(total) = line.total
                && let Some(p) = total.amount().unit_price(qty)
            {
                row.write(R.price, p);
            }
            if let Some(vat) = line.vat {
                row.write(R.vat, vat.amount());
            }
            Some(row)
        })
        .collect();
    *doc.rows_mut(GOODS) = rows;
    doc.header.write(H.accompanying_documents, accompanying);
}

/// «Товарно-транспортна накладна»: no entries, no movements; posting marks it complete.
pub struct TransportNoteType;

/// The mass of a unit of an item from its card (`weightKg`, [`TransportOnItem`]).
fn unit_weight(
    ctx: &dyn engine::BoundedReads,
    item: &Ref<engine::kinds::Item>,
) -> Result<Option<Qty>> {
    let card = ctx.catalog_item(&item.id())?;
    Ok(card
        .data
        .read(TransportOnItem::F.weight_kg)?
        .filter(|w| w.is_positive()))
}

impl DocumentType for TransportNoteType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            TRANSPORT_NOTE,
            "Товарно-транспортна накладна",
            "Товарно-транспортні накладні",
        )
        .total_labels(&TransportNoteTotals::LABELS)
        .number_prefix("ТТН-")
        .printable()
        .based_on(&[SALES_INVOICE, SUPPLIER_RETURN])
        // The note is drawn up to carry the goods of the sale (or of the return). It takes nothing
        // the sale accrued, so its date is the date of the carriage.
        .base_date(BaseDate::may_precede("a consignment note is drawn up for the carriage of the goods of the sale or of the return: it takes nothing its base accrued, its date is the date of the carriage (Правила № 363 п. 11.3)"))
        // The consignee may be someone other than the buyer (a delivery to a third party on the
        // buyer's order); the note books nothing by its parties.
        .base_side_none("the consignee may be another person than the buyer or the supplier of the return (a delivery to a third party); the note books nothing by its parties")
        .header_of::<TransportNoteHeader>()
        .facet(
            "Автомобіль",
            &[
                H.vehicle_make.name(),
                H.vehicle_model.name(),
                H.vehicle_type.name(),
                H.vehicle_reg_number.name(),
            ],
        )
        .facet(
            "Причіп",
            &[
                H.trailer_make.name(),
                H.trailer_model.name(),
                H.trailer_type.name(),
                H.trailer_reg_number.name(),
            ],
        )
        .facet(
            "Характеристики",
            &[
                H.length.name(),
                H.width.name(),
                H.height.name(),
                H.gross_weight_with_cargo.name(),
            ],
        )
        .tables_of::<TransportNoteTables>()
        .totals_of::<TransportNoteTotals>()
    }

    /// The amount of a row is its quantity × its price with VAT; the places and the gross weight
    /// are derived fields ([`PLACES`], [`GROSS_WEIGHT`]).
    fn fill(&self, _ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let t = TransportNoteTotals::F;
        let (mut weight, mut places, mut total, mut vat) =
            (Qty::ZERO, Qty::ZERO, Amount::ZERO, Amount::ZERO);
        for row in doc.rows_mut(GOODS).iter_mut() {
            // A draft row without a quantity adds nothing yet.
            let Some(qty) = row.read(R.qty)? else {
                continue;
            };
            if let Some(price) = row.read(R.price)? {
                row.write(R.amount, price * qty);
            }
            // The places and the gross weight are derived fields ([`PLACES`], [`GROSS_WEIGHT`]).
            if let Some(w) = row.read(R.gross_weight_kg)? {
                weight += w;
            }
            if let Some(p) = row.read(R.places)? {
                places += p;
            }
            if let Some(a) = row.read(R.amount)? {
                total += a;
            }
            if let Some(v) = row.read(R.vat)? {
                vat += v;
            }
        }
        doc.totals.write(t.gross_weight_kg, weight);
        doc.totals.write(t.places, places);
        doc.totals.write(t.total, total);
        doc.totals.write(t.vat, vat);
        Ok(())
    }

    /// [`Phase::Edit`] warns about an item without a unit mass (the gross weight is entered by
    /// hand); [`Phase::Commit`] checks the mandatory details of ст. 48 ч. 3 Закону № 2344-III.
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => edit_warnings(ctx, doc, out),
            Phase::Commit => {
                commit_errors(doc, out)?;
                Ok(())
            }
            Phase::Withdraw => Ok(()),
        }
    }

    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        // A consignment note books nothing; posting marks it complete.
        Ok(MovementSet::new())
    }
}

/// Rows with a blank gross weight whose item has no unit mass.
fn edit_warnings(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    out: &mut DocChecks,
) -> Result<()> {
    let t = TransportNoteTables::F;
    for (i, row) in doc.rows(GOODS).iter().enumerate() {
        if !row.blank_at(R.gross_weight_kg) {
            continue;
        }
        let Some(item) = row.read(R.item)? else {
            continue;
        };
        if unit_weight(ctx, &item)?.is_none() {
            out.notice(Notice::on(
                TradeNotice::TransportUnitWeightMissing,
                t.goods.row_error(
                    i,
                    R.gross_weight_kg,
                    format!(
                        "Товар «{}»: не зазначено масу одиниці — масу брутто введіть вручну",
                        ctx.repr(&item.id().to_string())?
                    ),
                ),
            ));
        }
    }
    Ok(())
}

/// Checks the note's mandatory details (ст. 48 ч. 3 Закону № 2344-III).
fn commit_errors(doc: &Document, out: &mut DocChecks) -> Result<()> {
    let blank = |v: Option<String>| v.is_none_or(|s| s.trim().is_empty());
    let law = "(ст. 48 Закону «Про автомобільний транспорт»)";
    let own = doc.header.read(H.own_transport)? == Some(true);
    if !own && doc.header.read(H.carrier)?.is_none() {
        out.error(H.carrier.error(format!(
            "Не зазначено автомобільного перевізника — обов'язковий реквізит ТТН {law}"
        )));
    }
    if doc.header.read(H.driver)?.is_none() || blank(doc.header.read(H.driver_license)?) {
        out.error(H.driver.error(format!(
            "Не зазначено водія (картку фізичної особи) та номер його посвідчення {law}"
        )));
    }
    if blank(doc.header.read(H.vehicle_reg_number)?) {
        out.error(H.vehicle_reg_number.error(format!(
            "Не зазначено реєстраційний номер транспортного засобу {law}"
        )));
    }
    if blank(doc.header.read(H.loading_point)?) || blank(doc.header.read(H.unloading_point)?) {
        out.error(H.loading_point.error(format!(
            "Не зазначено пункти завантаження і розвантаження {law}"
        )));
    }
    if doc.rows(GOODS).is_empty() {
        out.error(super::common::no_rows(TransportNoteTables::F.goods, false));
    }
    Ok(())
}
