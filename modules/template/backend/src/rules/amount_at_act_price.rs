//! `template.amount_at_act_price` (template Т5 `RateTimesBase`): the amount of every
//! `template.balance` movement an act writes is its quantity × the price of its line in the act.
//! The values on safekeeping are kept at the prices of the acceptance acts (Інструкція № 291,
//! рах. 02 **(unverified)**). Posting computes the amount itself, so a difference is a defect of
//! the program (1008).
//!
//! The rule's owner supplies the rate ([`RateOf::Custom`]): the price of the document line the
//! movement comes from (an act numbers its movements as its lines). A recorder without the table of
//! values (the opening balances) has no price and is not judged.

use engine::invariants::{CheckCtx, Formula, Rate, RateBreach, RateOf, RateTimesBase, Tolerance};
use engine::prelude::*;
use engine::{Basis, Cost, Gate, Level, Outcome, RecorderData, RuleMeta};

use super::SINCE;
use crate::documents::template_operation::{GoodsLine, OperationTables};
use crate::model::MODULE;
use crate::registers::TEMPLATE_BALANCE;
use crate::registers::template_balance::F;

/// Code of the rule.
pub const CODE: &str = "template.amount_at_act_price";

/// The Rust test of the violation (the posting of the act always multiplies).
pub const VIOLATION_TEST: &str = "modules/template/backend/tests/it/rules.rs::a_movement_off_the_price_of_the_act_is_rolled_back";

/// The price of the movement's line (the prices of a document are read once per check). A movement
/// that matches no line of the act has no price and is not judged (there are none: an act numbers
/// its movements as its lines, from 1); a price that cannot be read back is a defect, not «no
/// price».
fn price(ctx: &CheckCtx<'_>, doc: &RecorderData, m: &StoredMovement) -> Result<Option<Rate>> {
    let prices = ctx.shared(&format!("template.prices:{}", doc.id), || {
        let Some(d) = ctx.read.document_opt(&doc.id)? else {
            return Ok(json!([]));
        };
        let mut out = Vec::new();
        for l in d.table(OperationTables::F.goods)? {
            out.push(json!(l.price.decimal().to_string()));
        }
        Ok(json!(out))
    })?;
    if m.line_no < 1 {
        return Ok(None);
    }
    let line = usize::try_from(m.line_no - 1)
        .map_err(|_| Error::internal(format!("{CODE}: line {} of a movement", m.line_no)))?;
    let Some(text) = prices.get(line).and_then(Value::as_str) else {
        return Ok(None);
    };
    let value = text.parse::<Decimal>().map_err(|_| {
        Error::internal(format!("{CODE}: the price `{text}` of line {}", m.line_no))
    })?;
    Ok(Some(Rate {
        code: GoodsLine::F.price.name().into(),
        value: kernel::Exact::new(value),
    }))
}

fn message(b: &RateBreach<'_>) -> String {
    format!(
        "Рядок {}: сума руху {} не дорівнює кількості {} × ціна акта {} = {} (різниця {})",
        b.movement.line_no,
        b.amount,
        b.base.decimal().normalize(),
        b.rate.value.decimal().normalize(),
        b.expected,
        b.difference
    )
}

fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::new("Інструкція № 291", "рах. 02"))
        .area(MODULE)
        .level(Level::L2)
        .gate(Gate::Commit)
        .outcome(Outcome::Bug)
        .since(SINCE)
        .cost(Cost::PerRecorder)
        .legal_paths(&[crate::documents::template_operation::TEMPLATE_OPERATION])
        .violation_test(VIOLATION_TEST)
}

/// The dimensions of the register a breach is shown by: the owner and the item (the names of its
/// fields).
const DIMS: &[&str] = &[F.counterparty.name(), F.item.name()];

/// The rule declaration (see the module documentation).
pub const RULE: RateTimesBase = RateTimesBase::on(
    CODE,
    "Сума цінностей на зберіганні — за ціною акта",
    "Інструкція № 291 рах. 02 (цінності на відповідальному зберіганні — за цінами приймально-передавальних актів) (норму ще звіряємо)",
    TEMPLATE_BALANCE,
    F.qty.name(),
    F.amount.name(),
    RateOf::Custom(price),
)
.source("primary")
.formula(Formula::OfBase)
.tolerance(Tolerance::Exact)
.dims(DIMS)
.message(message)
.cause("Сума руху регістру обчислена не як кількість × ціна рядка акта")
.fix("Повідомте про помилку програми (Ctrl+Shift+B)")
.meta(meta);
