//! The checks of a write-off: the store (at sale prices), the count, the rows, the culpable person
//! and the amount to recover, and natural loss within the norms of the groups (п. 5–7 Інструкції до
//! наказу № 88).

use engine::prelude::*;
use engine::typed::FieldSet;
use engine::typed::{DocDraft, DocInvariants};

use super::natural_loss::{line_norm, natural_loss};
use super::{
    LossKind, Reason, RetailWriteoff, WriteoffHeader, WriteoffLine, WriteoffTables, off_lines,
};
use crate::documents::common::{
    GOODS_LABEL, check_store_item, item_info, path, row_msg, store_field_name, store_for_validation,
};
use crate::documents::retail_inventory::InventoryHeader;
use crate::documents::retail_regrading_offset::shortage_left;
use crate::model::policy::RetailPolicy;

/// The invariants of «Списання товарів у роздробі» (`engine::typed::DocInvariants`).
impl DocInvariants for RetailWriteoff {
    type Reading = DocDraft<RetailWriteoff>;

    fn check_reads(
        draft: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        draft.strict_problems()?;
        let doc = &draft.doc;
        let h = &draft.header;
        let store = store_for_validation(ctx, doc, h.store.store, errors)?;
        if let Some(s) = &store
            && let Err(Error::Validation { messages }) = s.require_sale_prices(store_field_name())
        {
            errors.extend(messages);
        }
        let itemised = store.as_ref().is_none_or(|s| s.item_accounting);
        let inventory = match h.inventory {
            Some(r) => ctx.document_opt(&r.id())?,
            None => None,
        };
        let inv_field = WriteoffHeader::F.inventory.name();
        if let Some(inv) = &inventory {
            if inv.date > doc.date {
                errors.push(FieldError::new(
                    inv_field,
                    "Інвентаризація пізніша за дату списання",
                ));
            }
            if store.as_ref().is_some_and(|s| {
                // saturate(input): `check_reads` reads a form, a card or a draft before it is
                // saved; the generic check on save reports a malformed field
                InventoryHeader::read_draft(&inv.header).value.store.store != Some(s.id)
            }) {
                errors.push(FieldError::new(
                    inv_field,
                    "Інвентаризацію проведено в іншому магазині",
                ));
            }
        }
        let goods = WriteoffTables::F.goods;
        let f = WriteoffLine::F;
        let rows = &draft.tables.goods;
        if rows.is_empty() {
            errors.push(FieldError::new(
                goods.name(),
                "Додайте хоча б один рядок товарів",
            ));
        }
        for (i, row) in rows.iter().enumerate() {
            let msg = |m: &str| row_msg(GOODS_LABEL, i, m);
            if itemised {
                match row.item {
                    Some(item) => check_store_item(ctx, item, path(goods, i, f.item), msg, errors)?,
                    None => errors.push(FieldError::new(
                        path(goods, i, f.item),
                        msg("не заповнено поле «Номенклатура»"),
                    )),
                }
                // saturate: a blank quantity counts as zero here and is rejected here as not
                // positive
                if !row.qty.unwrap_or_default().is_positive() {
                    errors.push(FieldError::new(
                        path(goods, i, f.qty),
                        msg("кількість має бути більшою за нуль"),
                    ));
                }
            // saturate: a blank sales value counts as zero here and is rejected here as not
            // positive
            } else if !row.sale.unwrap_or_default().is_positive() {
                errors.push(FieldError::new(
                    path(goods, i, f.sale),
                    msg("вкажіть суму нестачі в цінах продажу"),
                ));
            }
            let kind = row.kind;
            // saturate: a blank amount to recover means none; only a negative one is rejected
            let recovery = row.recovery_amount.unwrap_or_default();
            if recovery.is_negative() {
                errors.push(FieldError::new(
                    path(goods, i, f.recovery_amount),
                    msg("сума до відшкодування не може бути від'ємною"),
                ));
            }
            if kind == Some(LossKind::Culpable) && row.culpable_person.is_none() {
                errors.push(FieldError::new(
                    path(goods, i, f.culpable_person),
                    msg("для нестачі з вини працівника вкажіть винну особу"),
                ));
            }
            let recovers = match kind {
                Some(LossKind::Culpable | LossKind::Spoilage) | None => true,
                Some(LossKind::NaturalLoss | LossKind::Unknown) => false,
            };
            if !recovers && recovery.is_positive() {
                errors.push(FieldError::new(
                    path(goods, i, f.recovery_amount),
                    msg("суму до відшкодування вказують лише для нестачі з вини працівника або для псування з винною особою"),
                ));
            }
            if kind == Some(LossKind::Spoilage)
                && recovery.is_positive()
                && row.culpable_person.is_none()
            {
                errors.push(FieldError::new(
                    path(goods, i, f.culpable_person),
                    msg("для псування із сумою до відшкодування вкажіть винну особу"),
                ));
            }
            if kind == Some(LossKind::NaturalLoss) && inventory.is_none() {
                errors.push(FieldError::new(
                    path(goods, i, f.kind),
                    msg("Природний убуток списується лише за результатами інвентаризації (п. 5 Інструкції № 88)"),
                ));
            }
            if kind == Some(LossKind::NaturalLoss) && h.reason == Some(Reason::Spoilage) {
                errors.push(FieldError::new(
                    path(goods, i, f.kind),
                    msg("природний убуток списують лише при нестачі, а не при псуванні"),
                ));
            }
        }
        if !errors.is_empty() {
            return Ok(());
        }
        let Some(store) = store else { return Ok(()) };
        // The quantity taken by a regrading offset of the count is not written off: natural loss
        // applies after the offset (Положення № 879, розд. IV п. 4 абз. 4).
        if let Some(inv) = &inventory
            && store.item_accounting
        {
            offset_taken(ctx, inv, &doc.id, &store, rows, errors)?;
        }
        // Collects all field errors together: a quantity over what is left of the shortage does not
        // hide the checks of a row's kind and of a group's norm. Natural loss must stay within the
        // norms of the groups.
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        let lines = off_lines(ctx, doc, &store, &policy)?;
        if !lines.iter().any(|l| l.kind == LossKind::NaturalLoss) {
            return Ok(());
        }
        // saturate: without a calculation of natural loss (there are no natural loss rows) there is
        // nothing to check
        let calcs = natural_loss(ctx, doc, &store, &lines)?.unwrap_or_default();
        let mut natural: Vec<Amount> = vec![Amount::ZERO; calcs.len()];
        for l in lines.iter().filter(|l| l.kind == LossKind::NaturalLoss) {
            let packaged = match l.item {
                Some(item) => item_info(ctx, item)?.packaged,
                None => false,
            };
            match line_norm(ctx, &calcs, l)? {
                Some(p) => natural[p] += l.sale,
                None if packaged => errors.push(FieldError::new(
                    path(goods, l.row, f.kind),
                    row_msg(
                        GOODS_LABEL,
                        l.row,
                        "штучні й фасовані товари не підлягають природному убутку (п. 7 Інструкції № 88)",
                    ),
                )),
                None => errors.push(FieldError::new(
                    path(goods, l.row, f.kind),
                    row_msg(
                        GOODS_LABEL,
                        l.row,
                        "для товару не встановлено норму природного убутку: він не входить у групу жодної норми",
                    ),
                )),
            }
        }
        for (c, n) in calcs.iter().zip(natural) {
            if n > c.applied {
                errors.push(FieldError::new(
                    goods.name(),
                    format!(
                        "Природний убуток групи «{}» ({}) більший за допустимий у межах норми ({}): \
                         норма {} % від товарообороту {}, фактична нестача {}{}. Скористайтеся «Розрахувати природний убуток»",
                        ctx.repr(&c.norm.group.to_string())?,
                        kernel::format_amount_ua(n),
                        kernel::format_amount_ua(c.applied),
                        c.norm.percent.value().normalize().to_string().replace('.', ","),
                        kernel::format_amount_ua(c.turnover),
                        kernel::format_amount_ua(c.shortage),
                        if c.used_elsewhere.is_positive() {
                            format!(
                                ", уже списано іншими документами за цією інвентаризацією {}",
                                kernel::format_amount_ua(c.used_elsewhere)
                            )
                        } else {
                            String::new()
                        }
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// Checks the rows of a count's write-off against the shortage left after the count's regrading
/// offsets and its other posted write-offs: writing off more of an item than that is an error on
/// the quantity of the item's first row.
fn offset_taken(
    ctx: &dyn engine::BoundedReads,
    count: &Document,
    doc_id: &Id,
    store: &crate::model::catalogs::Store,
    rows: &[<WriteoffLine as engine::typed::FieldSet>::Draft],
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    // What the documents of the count took, of any date, this write-off aside.
    let took = engine::typed::Taken::of(ctx, engine::typed::AnyDocRef(count.id), doc_id)?;
    let left = shortage_left(ctx, count, store, took.docs()?)?;
    let mut by_item: Vec<(engine::typed::Ref<engine::kinds::Item>, usize, Qty)> = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let Some(item) = row.item else { continue };
        // saturate: a blank value reads as its default; the document invariants reject fields that
        // must not be blank
        let qty = row.qty.unwrap_or_default();
        match by_item.iter_mut().find(|(it, _, _)| *it == item) {
            Some(e) => e.2 += qty,
            None => by_item.push((item, i, qty)),
        }
    }
    let f = WriteoffLine::F;
    for (item, first, qty) in by_item {
        let Some(l) = left.get(&item) else { continue };
        if !(l.offset + l.written).is_positive() || qty <= l.rest {
            continue;
        }
        let name = ctx.repr(&item.id().to_string())?;
        // What took the shortage: the offset of the regrading and the write-offs already posted on
        // the count.
        let mut why: Vec<String> = Vec::new();
        if l.offset.is_positive() {
            why.push(format!(
                "{} зараховано заліком пересортиці (Положення № 879, розд. IV п. 4 абз. 4: природний убуток — після заліку)",
                engine::format::qty(l.offset)
            ));
        }
        if l.written.is_positive() {
            why.push(format!(
                "{} уже списано іншими документами",
                engine::format::qty(l.written)
            ));
        }
        errors.push(FieldError::new(
            path(WriteoffTables::F.goods, first, f.qty),
            row_msg(
                GOODS_LABEL,
                first,
                &format!(
                    "з нестачі «{name}» за інвентаризацією {}: {}; списати можна лише решту — {}",
                    count.number,
                    why.join(", "),
                    engine::format::qty(l.rest)
                ),
            ),
        ));
    }
    Ok(())
}
