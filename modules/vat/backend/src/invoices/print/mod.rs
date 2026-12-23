//! What the print forms of the tax invoice and the adjustment calculation share (the print forms
//! themselves live in the folders of their documents): the official form filled from the values of
//! the XML ([`blank`]) and the reference lines below it ([`common`]). Templates live in
//! `modules/vat/backend/templates/`; shared blocks are in `templates/vat.typ`.

pub mod blank;
pub mod common;
