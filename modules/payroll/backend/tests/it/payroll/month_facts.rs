//! The memo of a month's accruals (`payroll_accruals::month_facts`). The excluded document is part
//! of the key: `None` (every movement) and `Some(document)` (all but its own) are two distinct
//! values, never mistaken for each other (`Option<AnyDocRef>` rather than a zero id for «no
//! document»).

use super::common::*;
use engine::posting::memo::CallMemo;
use engine::prelude::*;
use engine::typed::AnyDocRef;
use mod_payroll::payroll::registers::payroll_accruals::month_facts;

#[test]
fn the_memo_keeps_every_movement_apart_from_all_but_a_document() {
    let mut t = app_on("2026-03-31");
    let org = t.org("ТОВ «Пам'ять місяця»");
    employee(
        &mut t,
        org,
        "Коваль Ірина Петрівна",
        "10000",
        json!({"hireDate": "2026-01-01"}),
    );
    let payroll = doc_id(&calculate_post(&mut t, org, "2026-03"));
    let march: Period = "2026-03".parse().expect("a month");
    let bound = MomentBound::end_of_day(date("2026-03-31"));
    t.read(|ctx| {
        let _memo = CallMemo::enter(ctx);
        assert!(CallMemo::is_open(ctx));
        let every = month_facts(ctx, &org, march, bound, None)?;
        assert!(
            every.iter().any(|f| f.recorder == payroll),
            "the payroll of March accrues in March"
        );
        let without = month_facts(ctx, &org, march, bound, Some(AnyDocRef(payroll)))?;
        assert!(
            without.iter().all(|f| f.recorder != payroll),
            "the movements of the document left out are not read"
        );
        assert!(without.len() < every.len());
        let again = month_facts(ctx, &org, march, bound, None)?;
        assert_eq!(again, every, "every movement again, from the memo");
        Ok(())
    });
}
