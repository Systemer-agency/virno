//! `template.statement_matches_ledger` (template Т9 `FormLine`): «Разом» of the statement of values
//! on safekeeping (the report `template.statement`, a form of this module) equals the debit balance
//! of 023 on its date, because reporting is based on the data of the books (Закон № 996-XIV ст. 11
//! ч. 1; the analytics equal the synthetic account, ст. 9 ч. 3 абз. 2). The statement is built from
//! the register, and the register mirrors 023, so a difference is a defect of the program. It is
//! judged at the end of the check's area (today for the whole database).
//!
//! The statement is a form of the rule's owner ([`FormSource`]: computed once per date and check),
//! and the balance is a term of the core ([`Term::Balance`]).

use std::collections::BTreeMap;

use engine::invariants::{
    BookSide, CheckCtx, FormLine, FormSource, LineBreach, LineCheck, Span, Term,
};
use engine::prelude::*;
use engine::{Area, Basis, Cost, Gate, Level, Outcome, RuleMeta};

use super::SINCE;
use crate::model::MODULE;
use crate::model::accounts::CUSTODY;
use crate::queries::balances::balances;

/// Code of the rule.
pub const CODE: &str = "template.statement_matches_ledger";

/// The test of the template (the public API cannot make the statement differ from 023).
pub const VIOLATION_TEST: &str = "engine/crates/engine/tests/it/integrity_templates.rs::form_line_compares_the_lines_of_a_form_with_the_books_and_gates_the_filing";

/// The statement on the date `span.to`: its line «Разом».
fn statement(ctx: &ReadCtx<'_>, org: &Id, span: &Span) -> Result<BTreeMap<String, Amount>> {
    Ok(BTreeMap::from([(
        "total".to_string(),
        balances(ctx, org, span.to, None)?.total,
    )]))
}

const STATEMENT: FormSource = FormSource {
    code: "template.statement",
    compute: statement,
};

/// One date: the end of the area, or today for the whole database.
fn dates(ctx: &CheckCtx<'_>, _org: &Id, area: &Area) -> Result<Vec<Span>> {
    let date = area.to.unwrap_or_else(|| ctx.read.today());
    Ok(vec![Span {
        from: date,
        to: date,
        label: format!("на {}", kernel::format_date_ua(date)),
    }])
}

fn message(b: &LineBreach<'_>) -> String {
    format!(
        "Відомість цінностей на відповідальному зберіганні {}: {} — {}, а {} — {} (різниця {})",
        b.span.label, b.check.left_name, b.left, b.check.right_name, b.right, b.difference
    )
}

fn link(org: &Id, b: &LineBreach<'_>) -> Link {
    Link::Report {
        code: "template.statement".into(),
        params: json!({"org": org, "date": b.span.to}),
    }
}

fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(
        "Закон № 996-XIV",
        "ст. 11 ч. 1",
        2026,
        4,
        1,
    ))
    .also(Basis::verified(
        "Закон № 996-XIV",
        "ст. 9 ч. 3 абз. 2",
        2026,
        4,
        1,
    ))
    .area(MODULE)
    .level(Level::L4)
    .gate(Gate::Integrity)
    .outcome(Outcome::Bug)
    .since(SINCE)
    .cost(Cost::PerOrgPeriod)
    .legal_paths(&[crate::documents::template_operation::TEMPLATE_OPERATION])
    .violation_test(VIOLATION_TEST)
}

/// The rule declaration (see the module documentation).
pub const RULE: FormLine = FormLine::new(
    CODE,
    "Відомість цінностей на відповідальному зберіганні дорівнює сальдо субрахунку 023",
    "Закон № 996-XIV ст. 11 ч. 1 (звітність — на підставі даних обліку), ст. 9 ч. 3 абз. 2",
    dates,
)
.checks(&[LineCheck::equal(
    "разом",
    &[(
        1,
        Term::Lines {
            form: STATEMENT,
            lines: &["total"],
        },
    )],
    &[(
        1,
        Term::Balance {
            accounts: &[CUSTODY.code()],
            side: BookSide::Debit,
        },
    )],
)
.named("разом у відомості", "дебетове сальдо субрахунку 023")])
.message(message)
.cause(
    "Відомість будується з регістру, а сальдо — з проводок: регістр розійшовся з субрахунком 023",
)
.fix("Повідомте про помилку програми (Ctrl+Shift+B)")
.link(link)
.meta(meta);
