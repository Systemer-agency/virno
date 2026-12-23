//! «Відомість цінностей на відповідальному зберіганні» (`template.statement`): the quantity and
//! value of the values on safekeeping on a date, by owner and item. It is the analytical accounting
//! of the sub-account 023 (Інструкція № 291, рах. 02), with a drill-down from a value to the
//! account card of 023 for that owner and item.

use engine::kinds::{Counterparty, Organization};
use engine::prelude::*;
use engine::report::{ColumnKey, std_params};
use engine::typed::{FieldSet, Ref, ReportParams};

use crate::model::accounts::CUSTODY;
use crate::queries::balances;
use crate::registers::template_balance::F;

/// Code of the report.
pub const TEMPLATE_STATEMENT: &str = "template.statement";

/// The parameters: one structure gives both their metadata and their typed reading (a parameter
/// without `Option` is required).
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct StatementParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "На дату")]
    pub date: Date,
    #[field(label = "Поклажодавець")]
    pub counterparty: Option<Ref<Counterparty>>,
}

/// The columns: each one's key and value type (`ColumnKey<T>`: a cell of another type does not
/// compile). A column for a dimension or resource of the register is keyed by the field's name
/// (`F.qty.name()`), so the key follows the record.
static OWNER: ColumnKey<String> = ColumnKey::flow(F.counterparty.name());
static ITEM: ColumnKey<String> = ColumnKey::flow(F.item.name());
static QTY: ColumnKey<Qty> = ColumnKey::flow(F.qty.name());
static AMOUNT: ColumnKey<Amount> = ColumnKey::flow(F.amount.name());

pub struct TemplateStatement;

impl Report for TemplateStatement {
    fn meta(&self) -> ReportMeta {
        // `of`: the owner is the module of the verb `m.report`; the place is `sections.rs`
        ReportMeta::of(
            TEMPLATE_STATEMENT,
            "Відомість цінностей на відповідальному зберіганні",
        )
        .params(StatementParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = StatementParams::from_params(params)?;
        let (org, date) = (p.org.id(), p.date);
        let b = balances(ctx, &org, date, p.counterparty)?;
        let mut r = ReportResult::new(
            "Відомість цінностей на відповідальному зберіганні",
            format!("на {}", kernel::format_date_ua(date)),
            vec![
                OWNER.column("Поклажодавець"),
                ITEM.column("Цінність"),
                QTY.column("Кількість"),
                AMOUNT.column("Сума"),
            ],
        );
        // The account card starts on the first day of the year, so it shows the opening balance and
        // every act.
        let from = Period::of(date).year_start().first_day();
        for row in &b.rows {
            let card = Drill::report(
                "account_card",
                std_params(
                    &org,
                    from,
                    date,
                    json!({"account": CUSTODY.code(), "sub1": row.item, "sub2": row.counterparty}),
                ),
            );
            r.rows.push(
                ReportRow::new(0)
                    .put(&OWNER, &row.counterparty_name)
                    .put(&ITEM, &row.item_name)
                    .put(&QTY, &row.qty)
                    .put(&AMOUNT, &row.amount)
                    .drill(AMOUNT.key(), card),
            );
        }
        r.totals.put(AMOUNT.key(), b.total);
        Ok(r)
    }
}
