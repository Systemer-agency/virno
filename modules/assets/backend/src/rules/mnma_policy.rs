//! `assets.mnma_policy` (Т10 `DocRecompute`): at commissioning, the wear of a low-value asset (112)
//! and of library funds (111) is 100 % or 50 % of the cost by the accounting policy in force on the
//! date of the document (the tax register of groups 10, 11 follows the same `mnmaMethod`). A dry
//! run of the repost of «Введення в експлуатацію» on the current data must write the entries and
//! movements that the document has recorded (the source `primary`).
//!
//! **Basis.** НП(С)БО 7 «Основні засоби», п. 27 абз. 2 (вартість малоцінних необоротних
//! матеріальних активів і бібліотечних фондів може амортизуватися в першому місяці використання
//! об'єкта в розмірі 100 % його вартості або 50 % — у першому місяці, решта 50 % — у місяці
//! вилучення з активів); ПКУ пп. 138.3.3 (групи 10, 11). The separate tax method
//! `assets.taxMnmaMethod` is retired: the rule reports a commissioning in an old database that was
//! posted while it differed from `mnmaMethod`, until the document is reposted (the tax is not
//! affected, because these groups are outside the differences of ст. 138). A posting that reads
//! anything else than the document and the policy of its date (the day of the call, the policy of
//! another date) would give another wear on the next repost. The same happens if the policy of that
//! date was changed after the posting (the document has to be reposted). A check without a period
//! reposts the documents of the month of the latest one.
//!
//! The Rust test of the template covers the violation case (the public API cannot make a posting
//! read outside its document).

use engine::invariants::DocRecompute;
use engine::{Basis, Cost, Gate, Level, Outcome, RuleMeta};

use super::np7;
use crate::documents::COMMISSIONING;

/// Code of the rule.
pub const CODE: &str = "assets.mnma_policy";

/// The Rust test of the template (a posting that does not reproduce).
pub const VIOLATION_TEST: &str = "engine/crates/engine/tests/it/integrity_templates.rs::doc_recompute_reports_a_posting_that_does_not_reproduce";

fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(np7("п. 27 абз. 2"))
        .also(Basis::new("Податковий кодекс України", "пп. 138.3.3"))
        .area("assets")
        .level(Level::L3)
        .gate(Gate::Integrity)
        .outcome(Outcome::Bug)
        .since("0.8.0")
        .cost(Cost::PerRecorder)
        .legal_paths(&[COMMISSIONING])
        .violation_test(VIOLATION_TEST)
}

/// See the module documentation.
pub const MNMA_POLICY: DocRecompute = DocRecompute::of(
    CODE,
    "Знос МНМА і бібліотечних фондів при введенні в експлуатацію — 100 % або 50 % вартості за обліковою політикою на дату документа: перепроведення відтворює проводки й рухи",
    "НП(С)БО 7 «Основні засоби», п. 27 абз. 2 (МНМА — 100 % або 50 / 50); ПКУ пп. 138.3.3 (групи 10, 11)",
    &[COMMISSIONING],
)
.sources(&["primary"])
.cause("Знос при введенні в експлуатацію залежить не лише від документа й облікової політики на його дату (змінено політику заднім числом або проведення читає дані іншого дня)")
.fix("Перепроведіть документ «Введення в експлуатацію»; якщо розбіжність лишається — повідомте про помилку програми (Ctrl+Shift+B)")
.meta(meta);
