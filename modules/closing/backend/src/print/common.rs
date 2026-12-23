//! Blocks shared by the print forms of the closing module: the template blocks `closing.typ`,
//! the blank date of filling and the amounts of the declarations, the signatures.

use engine::prelude::*;
use print::data::{Frame, Signature, Table};
use print::format;
use serde::Serialize;

/// The data of a calculation certificate for a document of the tax on withdrawn capital
/// (`capital_withdrawal.typ`, `capital_withdrawal_return.typ`): the mandatory details of a primary
/// document (ст. 9 Закону № 996-XIV), the calculation, the entries and the signatures.
#[derive(Serialize)]
pub struct CertificateData {
    pub frame: Frame,
    pub title: &'static str,
    pub number: String,
    pub date: String,
    pub org: Party,
    /// The content of the operation: label and value.
    pub info: Vec<[String; 2]>,
    pub calc: Table,
    pub entries: Vec<String>,
    pub words: String,
    pub note: String,
    pub signatures: [Signature; 2],
}

/// The signatures of a certificate: drawn up by the chief accountant, approved by the head.
pub fn certificate_signatures(org: &Party) -> [Signature; 2] {
    [
        Signature::accountant("Склав", org),
        Signature::new("Затверджую", "Керівник", &org.director_name),
    ]
}

/// A row of the content of an operation.
pub fn info(label: &str, value: impl Into<String>) -> [String; 2] {
    [label.to_string(), value.into()]
}

/// Main template blocks of the module (`#import "/closing.typ": *`).
pub const CLOSING_TYP: &str = include_str!("../../templates/closing.typ");
/// Virtual path of [`CLOSING_TYP`].
pub const CLOSING_TYP_PATH: &str = "/closing.typ";

/// The date of filling a declaration, written in by hand when it is signed, so the print form does
/// not depend on the day it is printed.
pub const BLANK_FILLING_DATE: &str = "«____» ______________ 20___ р.";

/// An amount in hryvnias for the declarations: blank for zero.
pub fn amount_text(a: Amount) -> String {
    format::amount_or_blank(a)
}

/// Signatures of financial statements and declarations: the director and the chief accountant
/// («Олег БОНДАРЕНКО»). The names are the signature names of the card ([`Party::director_name`],
/// [`Party::accountant_name`]: [`engine::kernel::SignatoryName`] of the field «… для підпису», else
/// of the full name). The XML of the declaration carries the same names (`HBOS`, `HBUH`), and the
/// form names them in the line «(Власне ім'я ПРІЗВИЩЕ (за наявності))» (наказ Мінфіну № 21 у ред.
/// наказу № 400; a name already written as a signature must not be turned round into «КОВАЛЬЧУК
/// АНДРІЙ»).
pub fn head_signatures(org: &Party, head_role: &str) -> Value {
    json!([
        {"role": head_role, "name": org.director_name},
        {"role": "Головний бухгалтер", "name": org.accountant_name},
    ])
}
