//! The module's permissions. The transfer from BAS / 1С creates the catalogs and posts the opening
//! balances of a whole organization, so it belongs to the accounting setup, not to «Головне», where
//! its screen is. The processor is restricted (`sections.rs`, `ProcessorMeta::restricted`): the
//! section bricks `main_view` and `main_work` do not include it, while the core's special brick
//! «Налаштування обліку» (`setup`) does. So whoever sets up the accounting transfers the data (the
//! chief accountant, the administrator).

use engine::access::{Grant, Part, Perm, ProcAction, bricks};

/// The code of the processor «Перенесення з BAS / 1С» (the menu, `sections.rs`; the methods name
/// it in their `ACCESS`).
pub const PROCESSOR: &str = "main.migration";

/// The closed processor in the brick `setup`: `RUN` (and the `VIEW` it implies).
pub const MIGRATION_TO_SETUP: Grant = Grant::into_brick(
    bricks::SETUP,
    &[Part::Perm(Perm::processor(PROCESSOR, ProcAction::Run))],
);
