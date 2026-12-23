//! The checks of «Списання товарів»: the goods rows, the account of each row and its subconto
//! (Інструкція № 291), the culpable person and the amount to recover, the conditional supply
//! (п. 198.5 ПКУ), and natural loss only «на підставі» a count (Положення № 879, розд. IV п. 4).

use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants};

use super::model::{
    StockWriteoff, StockWriteoffHeader, StockWriteoffHeaderDraft, StockWriteoffTables,
    WriteoffLine, WriteoffLineDraft, WriteoffReason,
};
use super::{natural_loss, reason_label};
use crate::documents::common::{GoodsRow, check_goods_rows, path, row_msg};
use crate::model::accounts::refuse_sale_store;
use crate::model::norms;

/// The invariants of «Списання товарів» (`engine::typed::DocInvariants`): the checks
/// before posting, all errors together.
impl DocInvariants for StockWriteoff {
    // The draft as the checks read it, before the structures: the reason and the account of a row
    // are read as their text. An unknown code is blank here; the generic check of the enum names
    // it, and the other errors of the rows are reported with it.
    type Reading = DocDraft<StockWriteoff>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let f = StockWriteoffHeader::F;
        let h = &doc.header;
        let goods = StockWriteoffTables::F.goods;
        let rows = &doc.tables.goods;
        let l = WriteoffLine::F;
        let goods_rows: Vec<GoodsRow> = rows
            .iter()
            .map(|r| GoodsRow {
                item: r.item,
                // saturate: a blank quantity is zero here: `check_goods_rows` reports a quantity that is not positive
                qty: r.qty.unwrap_or_default(),
            })
            .collect();
        check_goods_rows(ctx, goods, (l.item, l.qty), &goods_rows, errors)?;
        refuse_sale_store(ctx, &doc.doc.org, f.warehouse, h.warehouse, errors)?;
        // The account of a row and its analytics are the parts of its cost address. The platform
        // checks their choice, the parts its account requires and the values beyond its slots
        // (Інструкція № 291).
        check_recovery(ctx, h, errors)?;
        // Положення № 879, розд. IV п. 4: the natural loss within the norms is written off only
        // against a shortage that a count found, because the norm is computed between two counts.
        if h.reason == Some(WriteoffReason::NaturalLoss)
            && natural_loss::base_count(ctx, &doc.doc)?.is_none()
        {
            errors.push(FieldError::new(f.reason.name(), natural_loss::NO_COUNT));
        }
        check_martial(ctx, &doc.doc, h, errors)?;
        check_conditional(ctx, &doc.doc, h, rows, errors)
    }
}

/// The reasons of п. 32-1 підрозд. 2 розд. XX ПКУ are allowed only on the dates the norm is in
/// force ([`norms::MARTIAL_DESTRUCTION`] for the period of martial law, [`norms::DEFENSE_TRANSFER`]
/// from 17.03.2022, Закон № 2120-IX). The transfer names its recipient, and a recipient is named
/// for the transfer only.
fn check_martial(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    h: &StockWriteoffHeaderDraft,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let f = StockWriteoffHeader::F;
    let switch = match h.reason {
        Some(WriteoffReason::MartialDestruction) => norms::MARTIAL_DESTRUCTION,
        Some(WriteoffReason::DefenseTransfer) => norms::DEFENSE_TRANSFER,
        Some(
            WriteoffReason::Shortage
            | WriteoffReason::Spoilage
            | WriteoffReason::NaturalLoss
            | WriteoffReason::Admin
            | WriteoffReason::Selling
            | WriteoffReason::Production
            | WriteoffReason::Overhead,
        )
        | None => {
            if h.recipient.is_some() {
                errors.push(FieldError::new(
                    f.recipient.name(),
                    "Отримувача вказують лише для підстави «Безоплатна передача для потреб оборони»; безоплатну передачу іншій особі оформлюйте документом «Безоплатна передача запасів»",
                ));
            }
            return Ok(());
        }
    };
    if !switch.in_force(ctx, doc.date)? {
        let since = switch
            .versions(ctx)?
            .iter()
            .filter(|v| v.value.trim() == "1")
            .map(|v| v.valid_from)
            .min();
        errors.push(FieldError::new(
            f.reason.name(),
            match since {
                Some(d) => format!(
                    "Підстава «{}» (п. 32-1 підрозд. 2 розд. XX ПКУ) діє з {}: на {} її застосувати не можна",
                    reason_label(h.reason),
                    kernel::format_date_ua(d),
                    kernel::format_date_ua(doc.date)
                ),
                None => format!(
                    "Підстава «{}» (п. 32-1 підрозд. 2 розд. XX ПКУ) на {} не діє",
                    reason_label(h.reason),
                    kernel::format_date_ua(doc.date)
                ),
            },
        ));
    }
    if h.reason == Some(WriteoffReason::DefenseTransfer) && h.recipient.is_none() {
        errors.push(FieldError::new(
            f.recipient.name(),
            "Вкажіть отримувача — військову частину чи інше формування Сил оборони (п. 32-1 підрозд. 2 розд. XX ПКУ, абз. 4)",
        ));
    }
    Ok(())
}

/// Checks of the conditional supply: only for a VAT payer; a row may have a VAT base only when the
/// flag is set, and it must not be negative.
fn check_conditional(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    h: &StockWriteoffHeaderDraft,
    rows: &[WriteoffLineDraft],
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let f = StockWriteoffHeader::F;
    let goods = StockWriteoffTables::F.goods;
    let l = WriteoffLine::F;
    // The recalculation clears the flag for a reason without a conditional supply
    // (`WriteoffReason::conditional_supply`).
    // saturate: a blank mark is no conditional supply
    let on = h.conditional_supply.unwrap_or(false);
    if on && !ctx.is_vat_payer(&doc.org, doc.date)? {
        errors.push(FieldError::new(
            f.conditional_supply.name(),
            "Організація не є платником ПДВ: податкові зобов'язання за п. 198.5 ПКУ не нараховуються",
        ));
    }
    for (i, row) in rows.iter().enumerate() {
        let Some(base) = row.vat_base else {
            continue;
        };
        if base.is_negative() {
            errors.push(FieldError::new(
                path(goods, i, l.vat_base),
                row_msg(i, "база ПДВ не може бути від'ємною"),
            ));
        } else if !on && !base.is_zero() {
            errors.push(FieldError::new(
                path(goods, i, l.vat_base),
                row_msg(
                    i,
                    "базу ПДВ вказують лише разом з «Нараховувати ПЗ з ПДВ (п. 198.5 ПКУ)»",
                ),
            ));
        }
    }
    Ok(())
}

/// Checks of the culpable person and the amount to recover: both or neither; only for a
/// shortage or spoilage; a positive amount; an income item that is not a group.
fn check_recovery(
    ctx: &dyn engine::BoundedReads,
    h: &StockWriteoffHeaderDraft,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let f = StockWriteoffHeader::F;
    let reason: Option<WriteoffReason> = h.reason;
    match (h.culpable_person, h.recovery_amount) {
        (None, None) => return Ok(()),
        (None, Some(a)) if a.is_zero() => return Ok(()),
        (None, Some(_)) => {
            errors.push(FieldError::new(
                f.culpable_person.name(),
                "Вкажіть винну особу, яка відшкодовує збиток",
            ));
            return Ok(());
        }
        (Some(_), _) if !WriteoffReason::chargeable(reason) => {
            errors.push(FieldError::new(
                f.culpable_person.name(),
                format!(
                    "Винну особу вказують лише для нестачі або псування, а не для підстави «{}»",
                    reason_label(reason)
                ),
            ));
            return Ok(());
        }
        (Some(_), a) if !a.is_some_and(|a| a.is_positive()) => errors.push(FieldError::new(
            f.recovery_amount.name(),
            "Вкажіть суму, яку відшкодовує винна особа: вона має бути більшою за нуль",
        )),
        (Some(_), _) => {}
    }
    match h.recovery_income_item {
        None => errors.push(FieldError::new(
            f.recovery_income_item.name(),
            format!("Не заповнено поле «{}»", f.recovery_income_item.label()),
        )),
        Some(id) => {
            if let Some(it) = ctx.catalog_item_opt(&id.id())?
                && it.is_group
            {
                errors.push(FieldError::new(
                    f.recovery_income_item.name(),
                    format!("«{}» — група статей доходів, оберіть статтю", it.name),
                ));
            }
        }
    }
    Ok(())
}
