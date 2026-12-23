//! D10: a DPS form package is correct. The registry of the forms reports the problems of the
//! package (`FormPackage::problems`: a code that is not a code of the XSD, a check that names no
//! field …) as findings of the module that registers the form (`AppBuilder::finding`, subject
//! `form:<code>`, text `форма «<code>»: <problem>`), not as a line of the log. They are errors of
//! `build`: a form that cannot be built is not offered.

use super::Mode;

/// A problem in a form package is an error of `build`.
pub(crate) const MODE: Mode = Mode::Error;
