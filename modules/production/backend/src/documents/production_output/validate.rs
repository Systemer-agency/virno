//! Checks «Звіт виробництва» (all errors at once, 1001): products and by-products, services, the
//! warehouses, the backflush materials and the returnable waste.

use engine::core_catalogs::ItemKind;
use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants, TypedRow};

use super::model::{
    BackflushLine, ProductLine, ProductionOutput, ProductionOutputHeader, ServiceLine, WasteLine,
};
use super::{MATERIALS, PRODUCTS, SERVICES, WASTE, main_product, material_keys};
use crate::documents::common::{
    MaterialLine, check_division, check_materials, check_product, path, row_msg,
};
use crate::model::catalogs::prod_bom::BomData;
use crate::model::fields;

/// The invariants of «Звіт виробництва» (`engine::typed::DocInvariants`): they report every error
/// of the document at once.
impl DocInvariants for ProductionOutput {
    type Reading = DocDraft<ProductionOutput>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let h = &doc.header;
        let f = ProductionOutputHeader::F;
        let p = ProductLine::F;
        check_division(ctx, &doc.doc, f.division.name(), h.division, errors)?;
        let products = &doc.tables.products;
        let services = &doc.tables.services;
        let materials = &doc.tables.materials;
        let waste = &doc.tables.waste;
        if products.is_empty() && services.is_empty() {
            errors.push(FieldError::new(
                PRODUCTS.name(),
                "Додайте випущену продукцію або виконані роботи (послуги)",
            ));
        }
        let (pname, plabel) = (PRODUCTS.name(), PRODUCTS.label());
        for (i, row) in products.iter().enumerate() {
            let by = row.by_product == Some(true);
            let allowed: &[ItemKind] = if by {
                fields::BYPRODUCT_KINDS
            } else {
                fields::PRODUCT_KINDS
            };
            check_product(
                ctx,
                &path(pname, i, p.item.name()),
                Some((plabel, i)),
                row.item,
                allowed,
                errors,
            )?;
            if !row.qty.is_some_and(|v| v.is_positive()) {
                errors.push(FieldError::new(
                    path(pname, i, p.qty.name()),
                    row_msg(plabel, i, "кількість має бути більшою за нуль"),
                ));
            }
            // saturate: a blank field of a draft is zero here; the check reports the blank field
            // itself
            let value = row.by_product_value.unwrap_or(Amount::ZERO);
            if by {
                if !value.is_positive() {
                    errors.push(FieldError::new(
                    path(pname, i, p.by_product_value.name()),
                    row_msg(plabel, i, "оцініть супутню продукцію: сума має бути більшою за нуль (НП(С)БО 16 п. 11)"),
                ));
                }
                match main_product(products, row.main_product) {
                None => errors.push(FieldError::new(
                    path(pname, i, p.main_product.name()),
                    row_msg(
                        plabel,
                        i,
                        "вкажіть основний продукт, собівартість якого зменшує супутня продукція",
                    ),
                )),
                Some(m) if Some(m) == row.item => errors.push(FieldError::new(
                    path(pname, i, p.main_product.name()),
                    row_msg(
                        plabel,
                        i,
                        "супутня продукція не може зменшувати собівартість самої себе",
                    ),
                )),
                Some(_) => {}
            }
            } else if !value.is_zero() {
                errors.push(FieldError::new(
                    path(pname, i, p.by_product_value.name()),
                    row_msg(plabel, i, "оцінку заповнюють лише для супутньої продукції"),
                ));
            }
            if let Some(b) = row.bom
                && let Some(spec) = ctx.catalog_item_opt(&b.id())?
                && spec.data.read(BomData::F.product)? != row.item
            {
                errors.push(FieldError::new(
                    path(pname, i, p.bom.name()),
                    row_msg(
                        plabel,
                        i,
                        &format!("специфікація «{}» складена для іншого продукту", spec.name),
                    ),
                ));
            }
        }
        let s = ServiceLine::F;
        for (i, row) in services.iter().enumerate() {
            check_product(
                ctx,
                &path(SERVICES.name(), i, s.item.name()),
                Some((SERVICES.label(), i)),
                row.item,
                &[ItemKind::Service],
                errors,
            )?;
            if !row.qty.is_some_and(|v| v.is_positive()) {
                errors.push(FieldError::new(
                    path(SERVICES.name(), i, s.qty.name()),
                    row_msg(SERVICES.label(), i, "кількість має бути більшою за нуль"),
                ));
            }
        }
        let needs_wh = !products.is_empty() || !waste.is_empty();
        if needs_wh && h.warehouse.is_none() {
            errors.push(FieldError::new(
                f.warehouse.name(),
                "Вкажіть склад, на який надходить продукція (відходи)",
            ));
        }
        if !materials.is_empty() {
            if h.backflush != Some(true) {
                errors.push(FieldError::new(
                f.backflush.name(),
                "Таблицю «Списано матеріалів за нормами» заповнено: увімкніть списання матеріалів у цьому документі або очистьте таблицю",
            ));
            }
            if h.materials_warehouse.is_none() {
                errors.push(FieldError::new(
                    f.materials_warehouse.name(),
                    "Вкажіть склад, з якого списуються матеріали",
                ));
            }
        }
        let lines: Vec<MaterialLine> = materials.iter().map(MaterialLine::from).collect();
        check_materials(
            ctx,
            &lines,
            MATERIALS.name(),
            MATERIALS.label(),
            material_keys(),
            None,
            errors,
        )?;
        let m = BackflushLine::F;
        for (i, row) in materials.iter().enumerate() {
            if main_product(products, row.product).is_none() {
                errors.push(FieldError::new(
                    path(MATERIALS.name(), i, m.product.name()),
                    row_msg(
                        MATERIALS.label(),
                        i,
                        "вкажіть продукт, на який списано матеріал",
                    ),
                ));
            }
        }
        let w = WasteLine::F;
        let (wname, wlabel) = (WASTE.name(), WASTE.label());
        for (i, row) in waste.iter().enumerate() {
            check_product(
                ctx,
                &path(wname, i, w.item.name()),
                Some((wlabel, i)),
                row.item,
                fields::WASTE_KINDS,
                errors,
            )?;
            if !row.qty.is_some_and(|v| v.is_positive()) {
                errors.push(FieldError::new(
                    path(wname, i, w.qty.name()),
                    row_msg(wlabel, i, "кількість має бути більшою за нуль"),
                ));
            }
            if row.price.is_some_and(|p| p.is_negative()) {
                errors.push(FieldError::new(
                    path(wname, i, w.price.name()),
                    row_msg(wlabel, i, "ціна не може бути від'ємною"),
                ));
            }
            if main_product(products, row.product).is_none() {
                errors.push(FieldError::new(
                    path(wname, i, w.product.name()),
                    row_msg(wlabel, i, "вкажіть продукт, від якого отримано відходи"),
                ));
            }
        }
        Ok(())
    }
}
