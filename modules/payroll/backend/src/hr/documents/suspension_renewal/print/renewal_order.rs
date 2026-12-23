//! `hr.suspension_renewal_order` — «Наказ про відновлення дії трудового договору», document
//! `hr.suspension_renewal`.
//!
//! There is no standard form. It prints the mandatory details of a primary document (ст. 9 Закону
//! № 996-XIV) and what абз. 5, 8 ч. 1 ст. 13 Закону № 2136-IX says about an early resumption: the
//! suspension order it cancels, the first working day, the notice to the employee «про необхідність
//! стати до роботи» and its date.

use engine::prelude::*;
use engine::typed::TypedRow;
use print::format;

use crate::hr::documents::suspension_renewal::{
    SUSPENSION_RENEWAL, SuspensionRenewalHeader, suspension_text,
};
use crate::payroll::{OrderData, employee_block};
use crate::print::common::expect_document;

/// The form code.
pub const RENEWAL_ORDER: &str = "hr.suspension_renewal_order";

/// Form `hr.suspension_renewal_order`.
pub struct RenewalOrder;

/// A text field of the draft that is filled.
fn filled(v: Option<String>) -> Option<String> {
    v.filter(|s| !s.trim().is_empty())
}

impl PrintForm for RenewalOrder {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            RENEWAL_ORDER,
            "Наказ про відновлення дії трудового договору",
        )
        .document(SUSPENSION_RENEWAL)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, "Наказ про відновлення дії трудового договору")?;
        // A draft prints too: the fields are read one by one, only the resumption is required.
        let f = SuspensionRenewalHeader::F;
        let resume = doc.header.read_req(f.resume_date)?;
        // No amounts, so no «Розрахунок склав» (`OrderData::calc`).
        let mut d = OrderData::new("Наказ про відновлення дії трудового договору", true);
        d.subject = "про відновлення дії трудового договору".into();
        (d.employee, d.department) = employee_block(ctx, doc, resume)?;
        d.line(
            "Підстава",
            "абз. 5, 8 ч. 1 ст. 13 Закону України «Про організацію трудових відносин в умовах воєнного стану»",
            None,
        );
        if let Some(s) = doc.header.read(f.suspension)?
            && let Ok(src) = ctx.document(&s.id())
        {
            d.line(
                "Скасовується призупинення",
                format!(
                    "дії трудового договору за наказом {}",
                    suspension_text(&src)?
                ),
                None,
            );
        }
        d.line(
            "Відновити дію трудового договору",
            format!(
                "з {} в повному обсязі; працівникові стати до роботи {}",
                format::date(resume),
                format::date(resume)
            ),
            None,
        );
        if let Some(notice) = doc.header.read(f.notice_date)? {
            let way = match filled(doc.header.read(f.notice_way)?) {
                Some(w) => format!(" ({w})"),
                None => String::new(),
            };
            d.line(
                "Працівника повідомлено",
                format!(
                    "{}{way} про необхідність стати до роботи (абз. 5 ч. 1 ст. 13)",
                    format::date(notice)
                ),
                None,
            );
        }
        if let Some(basis) = filled(doc.header.read(f.basis)?) {
            d.line("Документ-підстава", basis, None);
        }
        d.build(ctx, doc)
    }
}
