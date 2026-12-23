//! D12: the result of `build` does not depend on the order of the modules, except for the declared
//! lists. It is a property for a test of the full application, not a step of `build`: the test
//! builds the application with the core first and the other modules in reverse order and compares
//! the sections of the snapshot (`meta.*`, `rpc.discover` and every demo database), allowing for
//! the declared lists named there. This file finds nothing in `build`.

use super::{Finding, Mode};
use crate::app::AppBuilder;

/// A finding of the order: an error. The test of the reverse order compares two builds and
/// fails itself; a check inside one build, if one appears, fails `build`.
pub(crate) const MODE: Mode = Mode::Error;

/// There is nothing to check within one build: comparing two orders is that test.
pub(crate) fn check(_b: &AppBuilder, _out: &mut [Finding]) {}
