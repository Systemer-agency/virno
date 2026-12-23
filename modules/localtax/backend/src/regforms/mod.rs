//! The module's tax returns through `regforms`: the module computes the values, and `regforms`
//! builds the XML by the official XSD, validates it and keeps the journal.
//!
//! Local tax returns are filed separately for every territorial community, to the community's tax
//! office (примітка 1 до J0602008, примітки 7, 8 до J0302108, примітка 8 до J0303604): the request
//! names the community (`params.community`), and the package is keyed by it in the journal and goes
//! to that office. The annual returns are due on 20 February of the reporting year itself; a
//! clarifying return repeats the lines of the filed one.
//!
//! There is one file per return, named by its code; [`common`] holds what several of them share.

pub mod common;
pub mod j0302006;
pub mod j0302108;
pub mod j0303604;
pub mod j0602008;
pub mod j0800108;

use engine::ModuleBuilder;

pub fn register(m: &mut ModuleBuilder<'_>) {
    j0602008::register(m);
    j0302108::register(m);
    j0303604::register(m);
    j0302006::register(m);
    j0800108::register(m);
}
