//! The special permissions that the platform's generic methods name: the change lock date
//! (`period.lock.set`), the accounting setup (norm versions), this database (`system.reset`), a
//! norm version in a closed period, and the program settings. The constants belong to the platform,
//! since a platform method does not name the accounting layer. The core declares them
//! (`access::Specials`), puts them into its bricks and re-exports them (`engine::access::SETUP`,
//! …), as it does with [`super::ADMIN_USERS`] and [`super::AUDIT`].

use super::perm::Special;

/// The change lock date (`period.lock.set`).
pub const PERIOD_LOCK: Special = Special::new("period_lock", "Дата заборони змін");

/// The accounting setup: the policy, the versions of the norms, the organizations, the wizard,
/// the chart, the transfer from BAS / 1С.
pub const SETUP: Special = Special::new("setup", "Налаштування обліку");

/// This database: copying, restoring and resetting it.
pub const ADMIN_BASES: Special =
    Special::new("admin_bases", "Ця база: копії, відновлення, скидання");

/// A norm version that touches closed months needs this in addition to `setup`. It is in the brick
/// of whoever closes and reopens the months. The use case that writes a version checks it after the
/// write (`ctx.access()`), once the data show which closed months the version touches, not through
/// a static `ACCESS`.
pub const NORM_CLOSED_PERIOD: Special =
    Special::new("norm_closed_period", "Версія норми в закритому періоді");

/// Program settings: change one or restore its default.
pub const SETTINGS: Special = Special::new("settings", "Налаштування програми");
/// Shared report variants: save, mark for deletion, import (`report.variant.*`). Every «<розділ>:
/// робота» brick has it and the «перегляд» level never does, because a variant is shared across the
/// database.
pub const REPORT_VARIANTS: Special = Special::new("report_variants", "Спільні варіанти звітів");
