//! The liabilities of п. 199.1 ПКУ as a part of the initial cost of non-current assets (НП(С)БО 7
//! п. 8 — «суми непрямих податків у зв'язку з придбанням (створенням) основних засобів (якщо вони не
//! відшкодовуються підприємству)»; `engine::ports::AssetTaxCost`).
//!
//! | the assets of the purchase | where from |
//! |---|---|
//! | a document of the receipt of assets | its rows |
//! | a tax invoice on an advance, or a purchase that names no assets | the card in the row, [`IncomingInvoiceRow::asset`] |
//!
//! The asset of an advance is not received yet, so its liabilities are capital investments (Дт 15x
//! Кт 641), never an expense of the month of the advance: НП(С)БО 16 п. 9.2 does not recognize an
//! advance as an expense either (Дт 15x before the receipt, not an intermediate account —
//! unverified). While no row names the asset, the liabilities are Дт 949, and
//! [`warn_of_unnamed_asset`] gives the entry that transfers them.

use engine::acc;
use engine::notice::Notice;
use engine::ports::{AcquiredAsset, AssetTaxCost, CapitalizedTax, TaxPart};
use engine::prelude::*;
use engine::typed::{Ref, TypedRow};
use engine::vat::VatRate;

use super::{liability_of, taxable_share, usage_of};
use crate::domain::rows::sums_by_rate;
use crate::invoices::documents::incoming_tax_invoice::source_of;
use crate::invoices::documents::rows::{IncomingInvoiceRow, InvoiceRow, ROWS};
use crate::model::codes::CreditUsage;
use crate::model::rates::money;
use crate::rules::VatNotice;

/// `(asset, amount, where it joins the cost)`.
pub(super) type Parts = Vec<(Ref<engine::assets::FixedAsset>, Amount, CapitalizedTax)>;

/// The assets the rows of a registration name.
fn named_assets(doc: &Document) -> Result<Vec<AcquiredAsset>> {
    let mut out = Vec::new();
    for r in doc.rows(ROWS) {
        if let Some(asset) = r.read(IncomingInvoiceRow::F.asset)?
            && let Some(rate) = r.read(InvoiceRow::F.vat_rate)?
            && let Some(vat) = r.read(InvoiceRow::F.vat)?
        {
            out.push(AcquiredAsset {
                asset,
                rate: rate.code().to_string(),
                vat,
            });
        }
    }
    Ok(out)
}

/// The liabilities `vat` of the purchase `doc` at `rate` that join the initial cost of its assets:
/// the sum by the VAT of every asset, an invoice with other goods — by their share; and the rest —
/// the other goods, an asset off the books or fully depreciated, a row without its asset — an
/// expense. `before` — the entries of the parts the same run has made.
pub(super) fn parts(
    ctx: &dyn PostingReads,
    doc: &Document,
    (rate, of_invoice): (&str, Amount),
    vat: Amount,
    (at, before): (MomentBound, &[GlEntry]),
) -> Result<(Parts, Amount)> {
    let none = Ok((Vec::new(), vat));
    let Some(port) = ctx.port::<dyn AssetTaxCost>() else {
        return none;
    };
    if doc.doc_type != crate::invoices::documents::INCOMING {
        return none;
    }
    let mut assets = match source_of(ctx, doc)? {
        Some(source) => port.acquired(ctx, &source)?,
        None => Vec::new(),
    };
    if assets.is_empty() {
        assets = named_assets(doc)?;
    }
    assets.retain(|a| a.rate == rate && a.vat.is_positive());
    if assets.is_empty() {
        return none;
    }
    let mut weights: Vec<Amount> = assets.iter().map(|a| a.vat).collect();
    let of_assets: Amount = weights.iter().copied().sum();
    // The rows of the invoice above the assets are of other goods.
    weights.push((of_invoice - of_assets).max_of(Amount::ZERO));
    let shares = crate::domain::sign::allocate(vat.abs(), &weights)?;
    let (mut parts, mut rest) = (Vec::new(), vat);
    for (a, share) in assets.iter().zip(shares) {
        let part = if vat.is_negative() { -share } else { share };
        if part.is_zero() {
            continue;
        }
        let tax = TaxPart {
            amount: part,
            at,
            writer: crate::calculators::vat_input_credit::CODE,
            before,
        };
        if let Some(c) = port.capitalize(ctx, &doc.org, a.asset, tax)? {
            rest -= part;
            parts.push((a.asset, part, c));
        }
    }
    Ok((parts, rest))
}

/// Warns of the liabilities of п. 199.1 ПКУ of a registration that are Дт 949 because the program does not
/// know the asset: the rows marked «Придбання необоротних активів» without the card, or a
/// registration without a document of purchase (an advance) and without the mark, whose rows may be
/// of an asset. The text has the entry of the transfer.
pub fn warn_of_unnamed_asset(
    ctx: &dyn PostingReads,
    doc: &Document,
    out: &mut DocChecks,
) -> Result<()> {
    if doc.doc_type != crate::invoices::documents::INCOMING
        || usage_of(doc)? != Some(CreditUsage::Mixed)
    {
        return Ok(());
    }
    let Some(share) = taxable_share(ctx, &doc.org, doc.date)?.map(|s| s.percent) else {
        return Ok(());
    };
    let source = source_of(ctx, doc)?;
    if source
        .as_ref()
        .is_some_and(|s| crate::model::sources::is_asset_acquisition(ctx.app(), &s.doc_type))
    {
        return Ok(());
    }
    let rows = doc.rows(ROWS);
    // The rows without the card: (the first one, its mark, their VAT by rate).
    let mut marked = std::collections::BTreeMap::<&str, Amount>::new();
    let (mut first, mut named) = (None, false);
    for (i, r) in rows.iter().enumerate() {
        if r.read(IncomingInvoiceRow::F.asset)?.is_some() {
            named = true;
            continue;
        }
        if r.read(IncomingInvoiceRow::F.non_current_assets)? != Some(true) {
            continue;
        }
        if let Some(rate) = r.read(InvoiceRow::F.vat_rate)?
            && let Some(vat) = r.read(InvoiceRow::F.vat)?
        {
            first.get_or_insert(i);
            *marked.entry(rate.code()).or_default() += vat;
        }
    }
    let known = first.is_some();
    if !known && (named || source.is_some()) {
        return Ok(());
    }
    let mut amount = Amount::ZERO;
    for (rate, sums) in sums_by_rate(rows)? {
        if !VatRate::parse(&rate).is_some_and(VatRate::is_taxed) {
            continue;
        }
        let whole = liability_of(sums.vat, Some(CreditUsage::Mixed), Some(share));
        if !known {
            amount += whole;
            continue;
        }
        let Some(vat) = marked.get(rate.as_str()).filter(|v| v.is_positive()) else {
            continue;
        };
        let other = (sums.vat - *vat).max_of(Amount::ZERO);
        let shares = crate::domain::sign::allocate(whole.max_of(Amount::ZERO), &[*vat, other])?;
        // saturate: two weights give two shares
        amount += shares.first().copied().unwrap_or_default();
    }
    if !amount.is_positive() {
        return Ok(());
    }
    let expense = acc::OTHER_OPERATING_EXPENSE_ITEMS.code();
    let sum = money(amount);
    let why = if known {
        format!(
            "за рядком «Придбання необоротних активів» проведено Дт {expense} Кт 641, бо в рядку немає картки активу. Це частина його первісної вартості"
        )
    } else {
        format!(
            "за ПН без документа надходження проведено Дт {expense} Кт 641. Якщо це аванс за необоротний актив, сума — частина його первісної вартості"
        )
    };
    let text = format!(
        "ПЗ за ст. 199 ПКУ {sum} {why}, а не витрати місяця (НП(С)БО 7 п. 8). Вкажіть картку в полі «Необоротний актив» рядка і проведіть документ ще раз — програма запише суму на рахунок 15. Або перенесіть її ручною операцією того самого місяця: Дт 152 (будівництво — 151, інші необоротні матеріальні активи — 153, нематеріальні — 154) з цим активом в аналітиці, Кт {expense} — {sum}"
    );
    out.notice(Notice::on(
        VatNotice::AssetOfAdvanceNotNamed,
        FieldError::new(
            format!(
                "{ROWS}[{}].{}",
                // saturate: an invoice without a marked row is named at its first row
                first.unwrap_or(0),
                IncomingInvoiceRow::F.asset.name()
            ),
            text,
        ),
    ));
    Ok(())
}
