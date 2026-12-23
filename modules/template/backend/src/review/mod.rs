//! The module's «Перевірка обліку»: a review with a threshold. A module made from the template
//! copies it: the review in `src/review/<review>.rs` (it only reads and never blocks:
//! `Remark::warning` / `Remark::info`), the versions of its threshold in the crate's data file
//! `review/<module>.yaml` (a number of professional judgement, with its basis; a number the law
//! gives is a norm), and cases of both kinds, with a remark and with none.
//!
//! `template.large_custody` flags a large value in storage: the amount of one item of one owner on
//! the sub-account 023 at the end of the period is over the threshold
//! `template.large_custody_amount` (in the template it is just an example of a threshold,
//! `basis: INTERIM`).

use engine::access::Perm;
use engine::invariants::Basis;
use engine::prelude::*;
use engine::review::{
    Identity, MarkRule, Remark, RemarkObject, Review, ReviewCtx, ReviewMeta, ReviewScope, Source,
    Threshold, ThresholdDef,
};
use serde_json::json;

use crate::queries::balances::balances;
use crate::reports::TEMPLATE_STATEMENT;

/// The code of the review.
pub const LARGE_CUSTODY: &str = "template.large_custody";

/// The threshold: from which amount of an item a value on the storage is large, грн.
pub const LARGE_CUSTODY_AMOUNT: Threshold<Amount> = Threshold::amount(
    "template.large_custody_amount",
    "Цінність на зберіганні велика, якщо дорожча за, грн",
);

const THRESHOLDS: &[ThresholdDef] = &[LARGE_CUSTODY_AMOUNT.def()];

/// Who sees it: the report «Відомість цінностей на зберіганні».
const SUBJECTS: &[Perm] = &[Perm::report(TEMPLATE_STATEMENT)];

/// The review `template.large_custody`.
pub struct LargeCustody;

impl Review for LargeCustody {
    fn meta(&self) -> ReviewMeta {
        ReviewMeta::new(
            LARGE_CUSTODY,
            "Великі цінності на зберіганні",
            "Цінності поклажодавця на субрахунку 023, сума яких на кінець періоду більша за поріг",
            Identity::AcrossPeriods,
            // The mark holds while the amount has not grown.
            MarkRule::Grows,
            // The source: the report «Відомість цінностей на зберіганні».
            Source::any_of(SUBJECTS),
        )
        .thresholds(THRESHOLDS)
        .area("Відповідальне зберігання")
        .norm(Basis::new("Інструкція № 291", "рах. 02, субрах. 023"))
        .since(crate::VERSION)
        .default_on(true)
    }

    fn run(&self, ctx: &ReviewCtx<'_>, scope: &ReviewScope, out: &mut Vec<Remark>) -> Result<()> {
        let Some(limit) = LARGE_CUSTODY_AMOUNT.on(ctx, scope.to)? else {
            return Ok(());
        };
        let read = ctx.read();
        for row in balances(&read, &scope.org, scope.to, None)?.rows {
            if row.amount <= limit {
                continue;
            }
            out.push(
                Remark::warning(
                    LARGE_CUSTODY,
                    format!(
                        "На зберіганні від {} — «{}» на {} грн",
                        row.counterparty_name,
                        row.item_name,
                        engine::format::amount(row.amount)
                    ),
                )
                .why(format!(
                    "Сума більша за поріг перевірки {} грн: перевірте акт і договір зберігання",
                    engine::format::amount(limit)
                ))
                .fix("Звірте залишок з поклажодавцем; поверніть цінності, строк зберігання яких минув")
                .object(RemarkObject::catalog_item(
                    "counterparty",
                    row.counterparty,
                    row.counterparty_name.clone(),
                ))
                .key(json!({"counterparty": row.counterparty, "item": row.item}))
                .magnitude(row.amount.decimal())
                .at(scope.to)
                .details(json!({"qty": row.qty, "amount": row.amount, "limit": limit}))
                .essence(json!({"counterparty": row.counterparty, "item": row.item})),
            );
        }
        Ok(())
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.review(LargeCustody)
        .thresholds(engine::threshold_data!("review/template.yaml"));
}
