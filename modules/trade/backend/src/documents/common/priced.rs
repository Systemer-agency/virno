//! The contract price of a row of a sale or a receipt ([`ContractPrice`]): the amount of the row
//! `price × qty` agreed with the buyer or the supplier, on the VAT side of the document, above
//! zero. A row priced at 0,00 is neither a sale nor a purchase but a free operation with its own
//! entries (bonus goods to a buyer are «Безоплатна передача запасів» with the purpose «Стимулювання
//! збуту» on 93; goods received free are taken at their fair value, НП(С)БО 9 п. 12), so the price
//! of such a row is rejected rather than posted silently.
//!
//! The rule has one source, the constructor of the kernel ([`ContractPrice::gross`] and
//! [`ContractPrice::net`] reject a price that is not above zero). The invariants of the documents
//! show the accountant this error on the row with the hint of the document ([`refuse_free_rows`]),
//! and the posting reads the rows only through [`Priced`], built by [`Priced::of`] with the same
//! check.

use engine::prelude::*;
use engine::typed::TableId;
use kernel::{ContractPrice, GrossAmount, NetAmount, ValueError};

use super::{Line, LineDraft, TradeRow, VatMode, read_doc_lines};
use crate::documents::model::LineFields;

/// The contract price of a row of `qty` at `price` in a document with the VAT mode `mode`: an
/// amount with VAT if the prices of the document include it, otherwise without VAT (VAT on top, or
/// no VAT at all). A price that is not above zero gives the error of the kernel.
pub fn contract_price(qty: Qty, price: Price, mode: VatMode) -> Result<ContractPrice, ValueError> {
    let amount = price * qty;
    match mode {
        VatMode::Included => ContractPrice::gross(GrossAmount::from_amount(amount)),
        VatMode::Excluded | VatMode::None => ContractPrice::net(NetAmount::from_amount(amount)),
    }
}

/// Adds errors for the draft rows priced at 0,00 that have a positive quantity (a negative price
/// and a quantity not above zero are errors of the generic row checks, `check_lines`). The error is
/// on the `price` field of the row: «<table>, рядок N: ціна 0,00 — <hint>».
pub fn refuse_free_rows<T, R: LineDraft>(
    table: TableId<T, impl Sized>,
    rows: &[R],
    hint: &str,
    errors: &mut Vec<FieldError>,
) {
    refuse_free_rows_but(table, rows, hint, |_| false, errors);
}

/// Like [`refuse_free_rows`], but skips the rows that `free` marks as provided free of charge (a
/// service of a sale marked «Безоплатно»).
pub fn refuse_free_rows_but<T, R: LineDraft>(
    table: TableId<T, impl Sized>,
    rows: &[R],
    hint: &str,
    free: impl Fn(&R) -> bool,
    errors: &mut Vec<FieldError>,
) {
    for (i, row) in rows.iter().enumerate() {
        let line = row.line();
        let (Some(qty), Some(price)) = (line.qty, line.price) else {
            // The generic row checks report a blank quantity or price.
            continue;
        };
        // Whether the amount is above zero does not depend on the side of VAT: the check reads no
        // VAT mode of the document (the posting builds the price with it, [`Priced::of`]).
        if qty.is_positive()
            && !price.is_negative()
            && !free(row)
            && contract_price(qty, price, VatMode::Excluded).is_err()
        {
            errors.push(table.row_error(i, LineFields::F.price, format!("ціна 0,00 — {hint}")));
        }
    }
}

/// The rows of a table of a sale or a receipt that have passed the check of their contract prices:
/// every row has one, except the rows marked as free of charge ([`Priced::of_but`]). Built only by
/// [`Priced::of`] and [`Priced::of_but`], read into the lines of the posting by [`priced_lines`].
pub struct Priced<'a, R> {
    rows: &'a [R],
}

impl<'a, R: TradeRow> Priced<'a, R> {
    /// Checks the rows of the table `table`: a row whose amount is not above zero gives an error on
    /// its `price` field with the text of the kernel (the invariants of the document reject it
    /// first, with the hint of the document).
    pub fn of<T>(table: TableId<T, impl Sized>, rows: &'a [R], mode: VatMode) -> Result<Self> {
        Self::of_but(table, rows, mode, |_| false)
    }

    /// Like [`Priced::of`], but accepts the rows that `free` marks as provided free of charge:
    /// their price is 0,00 because of the mark, not because it is missing (a service of a sale
    /// marked «Безоплатно»).
    pub fn of_but<T>(
        table: TableId<T, impl Sized>,
        rows: &'a [R],
        mode: VatMode,
        free: impl Fn(&R) -> bool,
    ) -> Result<Self> {
        for (i, row) in rows.iter().enumerate() {
            let l = row.line();
            if free(row) {
                continue;
            }
            if let Err(e) = contract_price(l.qty, l.price, mode) {
                let err = table.row_error(i, LineFields::F.price, e.to_string());
                return Err(Error::field(err.field, err.message));
            }
        }
        Ok(Priced { rows })
    }

    /// The rows, each with its contract price.
    pub fn rows(&self) -> &'a [R] {
        self.rows
    }
}

/// The lines of a one-table return whose rows have their contract prices ([`read_lines`]).
pub fn priced_read_lines<R: TradeRow>(
    rates: &engine::vat::VatRates,
    rows: Priced<'_, R>,
    mode: VatMode,
    currency: kernel::Currency,
) -> Vec<Line> {
    super::read_lines(rates, rows.rows, mode, currency)
}

/// The lines of a two-table sale or receipt whose goods rows have their contract prices
/// ([`read_doc_lines`]).
pub fn priced_lines<G: TradeRow, S: TradeRow>(
    rates: &engine::vat::VatRates,
    goods: Priced<'_, G>,
    services: &[S],
    mode: VatMode,
    currency: kernel::Currency,
) -> (Vec<Line>, Vec<Line>) {
    read_doc_lines(rates, goods.rows, services, mode, currency)
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::testing::amount;

    fn price(s: &str) -> Price {
        s.parse().expect("price")
    }

    #[test]
    fn a_price_of_zero_is_no_contract_price_in_any_mode() {
        for mode in [VatMode::Included, VatMode::Excluded, VatMode::None] {
            assert!(contract_price(Qty::from_int(2), price("0"), mode).is_err());
        }
    }

    #[test]
    fn the_side_of_vat_follows_the_mode() {
        let gross =
            contract_price(Qty::from_int(10), price("60"), VatMode::Included).expect("price");
        assert!(matches!(gross.side(), kernel::PriceSide::Gross(g) if g.amount() == amount("600")));
        let net = contract_price(Qty::from_int(10), price("50"), VatMode::Excluded).expect("price");
        assert!(matches!(net.side(), kernel::PriceSide::Net(n) if n.amount() == amount("500")));
    }
}
