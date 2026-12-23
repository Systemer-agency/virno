//! Structures of the DPS and Derzhstat forms, generated from the official XSD of
//! `engine/crates/regforms/xsd` at build time (`build.rs`). We follow the XSD as it is (the
//! Conformist pattern).
//!
//! # What is generated
//!
//! For the body `DECLAR/DECLARBODY` of every embedded schema ([`crate::schemas::SCHEMAS`]):
//!
//! * a structure named after the form (`J0302006`) with a public field per XSD element, named
//!   exactly like the tag (`R041G3`, `T1RXXXXG2S`) and typed by the format of its XSD type
//!   ([`value`]: `DGdecimal2` → [`Dec2`], `DGDate` → [`NaiveDate`], `DGchk` → `bool` …):
//!   * a table column (`ROWNUM`): [`Column<T>`];
//!   * a mark: `bool`;
//!   * a required element (`minOccurs ≥ 1` along the path, not in a choice): the value itself, set
//!     through the structure `<Form>Required` of [`new`](J0302006::new); a structure without
//!     required elements is `Default`;
//!   * any other element and every standard field that [`crate::autofill`] fills from the card
//!     (`HNAME`, `HTIN`, `HZY`, `HBOS` …, the constants of [`standard`]): `Option<T>`;
//! * typed tags of the fields as associated constants (`J0200126::R11GB: Tag<Dec0>`), for
//!   describing the lines (`FieldSpec::of(J0200126::R11GB, "1.1", "…")`) and for reading
//!   [`FormData`] by tag ([`Tag::name`]);
//! * `<Form>Code`, the codes of the forms with this body: forms with identical bodies (the editions
//!   J… of a legal entity and F… of an individual: `J1201016` / `F1201016`) share one structure,
//!   and the other codes are type aliases (`pub type F1201016 = J1201016`);
//! * [`Form`]: [`Form::FIELDS`] (the body in XSD order), [`Form::write`], [`Form::read`],
//!   [`Form::into_data`]; a structure with a single code also converts with `FormData::from`, so it
//!   goes straight into [`Filled::new`](crate::Filled::new) and
//!   [`Filled::annex`](crate::Filled::annex).
//!
//! A new edition of a form is a new XSD: the generated structure changes with it, and the compiler
//! shows every place where the filling code no longer fits the schema. XSD validation of the
//! written file remains the second line of defence ([`crate::assemble`]).
//!
//! # How a module fills a form
//!
//! ```
//! use kernel::Amount;
//! use regforms::Filled;
//! use regforms::document::FormData;
//! use regforms::forms::{Dec2, Fixed, Int, J0302006, J0302006Required, J0320106, J0320106Required};
//! use regforms::values::FieldValue;
//! use rust_decimal::Decimal;
//!
//! // annex 1 of the ecological tax: one row per pollutant
//! let tax = Amount::new(Decimal::new(12345, 2));
//! let mut annex = J0320106::new(J0320106Required {
//!     HNY: Int::from(1u32),
//!     HNUM: Int::from(1u32),
//!     HKATOTTG1: "UA80000000000093317".into(),
//! });
//! annex.T1RXXXXG2S.set(1, "0001");
//! annex.T1RXXXXG3.set(1, Fixed::<6>::round(Decimal::new(15, 1)));
//! annex.T1RXXXXG5.set(1, tax);
//! annex.R004G5 = Some(tax.into());
//!
//! let mut main = J0302006::new(J0302006Required { HNUM: Int::from(1u32) });
//! main.R041G3 = Some(Dec2::from(tax));
//! main.R005G1 = Some(Int::from(1u32));
//!
//! let filled = Filled::new(main).annex(FormData::from(annex).with_doc_count(1));
//! assert_eq!(filled.main.code, "J0302006");
//! assert_eq!(filled.main.get("R041G3"), Some(&FieldValue::Number(tax.decimal())));
//! assert_eq!(
//!     filled.annexes[0].rows["T1RXXXXG2S"][&1],
//!     FieldValue::Text("0001".into())
//! );
//! ```
//!
//! # What the compiler checks
//!
//! Each block below does not compile; the comment says why.
//!
//! A line that the XSD of the form does not have:
//!
//! ```compile_fail
//! let mut f = regforms::forms::J0200126::new();
//! f.R999GB = None; // the VAT return has no line R999GB
//! ```
//!
//! A sum with kopecks in a whole-hryvnia line (`DGdecimal0`). The module has to round explicitly,
//! with `Dec0::round_uah(sum)`, because regforms does not round:
//!
//! ```compile_fail
//! let sum = kernel::Amount::new(rust_decimal::Decimal::new(2002469, 2));
//! let mut f = regforms::forms::J0200126::new();
//! f.R11GB = Some(sum.into());
//! ```
//!
//! ```
//! let sum = kernel::Amount::new(rust_decimal::Decimal::new(2002469, 2));
//! let mut f = regforms::forms::J0200126::new();
//! f.R11GB = Some(regforms::forms::Dec0::round_uah(sum));
//! assert_eq!(f.R11GB.unwrap().decimal(), rust_decimal::Decimal::from(20025));
//! ```
//!
//! A required element left out (`HNUM` of the ecological tax return):
//!
//! ```compile_fail
//! use regforms::forms::{J0302006, J0302006Required};
//! let f = J0302006::new(J0302006Required {});
//! ```
//!
//! A table column filled in as a single field:
//!
//! ```compile_fail
//! use regforms::forms::{Dec2, J0302006, J0302006Required, J0320106, J0320106Required, Int};
//! let mut a = J0320106::new(J0320106Required {
//!     HNY: Int::from(1u32),
//!     HNUM: Int::from(1u32),
//!     HKATOTTG1: String::new(),
//! });
//! a.T1RXXXXG5 = Some(Dec2::from(1));
//! ```
//!
//! The data of a structure written under another form's code:
//!
//! ```compile_fail
//! use regforms::forms::{J0200126, J0200526Code};
//! let d = J0200126::new().into_data(J0200526Code::J0200526);
//! ```
//!
//! `FormData::set` works too, and both write the same [`FormData`].
#![expect(
    clippy::struct_excessive_bools,
    reason = "the structs generated from the XSD of the DPS forms (build.rs): a flag per element of the form, not a state"
)]
#![allow(
    non_snake_case,
    reason = "the fields of the generated structures are named exactly as the XSD tags (`R041G3`)"
)]

pub mod value;

use chrono::NaiveDate;

use crate::document::{FormData, Issue};
use crate::xsd::FieldKind;
pub use value::{
    Column, Dec0, Dec1, Dec2, FieldDesc, Fixed, Form, FormCode, Int, Number, Slot, Tag, Value,
};

include!(concat!(env!("OUT_DIR"), "/forms.rs"));

/// The note on the official form that makes the field `tag` of the form `code` required in every
/// document ([`BLANK_REQUIRED`], the overlay
/// `engine/crates/regforms/xsd/<package>/blank-required.tsv`); `None` if the form does not require
/// it unconditionally.
pub fn blank_required(code: &str, tag: &str) -> Option<&'static str> {
    BLANK_REQUIRED
        .iter()
        .find(|(c, t, _)| *c == code && *t == tag)
        .map(|(_, _, note)| *note)
}
