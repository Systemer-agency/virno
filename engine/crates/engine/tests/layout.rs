//! Zero cost, formally: the value types of `engine::platform::typed` are laid out as the primitive
//! under them (`#[repr(transparent)]`, the check `newtype-transparent` of
//! `cargo xtask check-deps`). They are the references (`Ref<T>`, `CapRef<C>`, `AnyDocRef`,
//! `HolderRef`), the accounts (`Account`, `PostingAccount`), the codes (`Code<K>`) and every type
//! the macros of the field values take (`number_value!`, `decimal_value!`, `plain_decimal_value!`,
//! `int_value!`, `code_value!`, `vat_side_value!`, `days_resource!`).
//!
//! The list of the macro types is not maintained by hand alone:
//! [`the_list_names_every_type_of_the_macros`] reads the macro invocations in the sources and fails
//! when a type a macro takes is not classified here. A new value type gets its own line (or is
//! listed as a composite, not a newtype).

#![allow(
    clippy::panic,
    reason = "a test crate: a source file that cannot be read stops the test"
)]

use std::collections::BTreeSet;
use std::mem::{align_of, size_of};

use engine::accounting::cash::register::HolderRef;
use engine::typed::{Account, AnyDocRef, CapRef, Code, PostingAccount, Ref};
use kernel::values::unit_codes::{CodedUnit, UnitCodes};
use kernel::*;

macro_rules! laid_out_as {
    ($($t:ty => $inner:ty),* $(,)?) => {{
        let mut wrong = Vec::new();
        $(
            if size_of::<$t>() != size_of::<$inner>() || align_of::<$t>() != align_of::<$inner>() {
                wrong.push(format!(
                    "{}: size {} align {}, {} has size {} align {}",
                    stringify!($t), size_of::<$t>(), align_of::<$t>(),
                    stringify!($inner), size_of::<$inner>(), align_of::<$inner>()
                ));
            }
        )*
        wrong
    }};
}

/// A marker for the kind of a reference.
struct Marker;

/// The types the macros of the field values take, laid out as their primitive.
const MACRO_NEWTYPES: &[&str] = &[
    "Amount",
    "Qty",
    "Price",
    "Rate",
    "Decimal",
    "Edrpou",
    "Rnokpp",
    "Iban",
    "Bic",
    "Mfo",
    "Kved",
    "Katottg",
    "Kspovo",
    "PostalCode",
    "Currency",
    "DocNumber",
    "UnitCodes",
    "Percent",
    "Discount",
    "PayPercent",
    "VatCreditCoef",
    "Share",
    "Hours",
    "DailyHours",
    "FractionalDays",
    "StaffUnits",
    "Days",
    "WorkingDays",
    "DayOfMonth",
    "Year",
    "Month",
    "Months",
    "NetAmount",
    "GrossAmount",
];

/// The types the macros take that are composites, not newtypes: an enum of two codes, a code with
/// its length, a kind of period with its end, and a fraction of two numbers.
// `Fraction` is two numbers, the numerator and the denominator.
const MACRO_COMPOSITES: &[&str] = &["EdrpouOrRnokpp", "Fraction", "IpnVat", "TaxPeriod"];

#[test]
fn value_types_of_typed_are_laid_out_as_their_primitive() {
    let wrong = laid_out_as!(
        // The references and the accounts of the platform.
        Ref<Marker> => Id,
        CapRef<Marker> => Id,
        AnyDocRef => Id,
        HolderRef => Id,
        Account => String,
        PostingAccount => String,
        Code<Marker> => String,
        // number_value!
        Amount => Decimal,
        Qty => Decimal,
        Price => Decimal,
        Rate => Decimal,
        Decimal => Decimal,
        // code_value!
        Edrpou => [u8; 8],
        Rnokpp => [u8; 10],
        Iban => String,
        Bic => String,
        Mfo => [u8; 6],
        Kved => [u8; 5],
        Katottg => [u8; 19],
        Kspovo => [u8; 4],
        PostalCode => [u8; 5],
        Currency => [u8; 3],
        DocNumber => String,
        UnitCodes => Vec<CodedUnit>,
        // decimal_value!, plain_decimal_value!
        Percent => Decimal,
        Discount => Decimal,
        PayPercent => Decimal,
        VatCreditCoef => Decimal,
        Share => Decimal,
        Hours => Decimal,
        DailyHours => Decimal,
        FractionalDays => Decimal,
        StaffUnits => Decimal,
        // int_value!, days_resource!
        Days => i64,
        WorkingDays => i64,
        DayOfMonth => u8,
        Year => i32,
        Month => u8,
        Months => u32,
        // vat_side_value!
        NetAmount => Amount,
        GrossAmount => Amount,
    );
    assert!(
        wrong.is_empty(),
        "value types that cost more than their primitive:\n{}",
        wrong.join("\n")
    );
}

/// Returns the first argument of each invocation of a macro in a source text (`name!(Type, …);` at
/// the start of a line).
fn invoked(text: &str, mac: &str) -> Vec<String> {
    let start = format!("{mac}!(");
    text.lines()
        .filter_map(|l| l.trim_start().strip_prefix(start.as_str()))
        .filter_map(|rest| rest.split([',', ')']).next())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty() && !t.starts_with('$'))
        .collect()
}

#[test]
fn the_list_names_every_type_of_the_macros() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/platform/typed");
    let mut taken = BTreeSet::new();
    for file in ["kernel_values.rs", "value.rs"] {
        let text = std::fs::read_to_string(dir.join(file))
            .unwrap_or_else(|e| panic!("{}: {e}", dir.join(file).display()));
        for mac in [
            "number_value",
            "decimal_value",
            "plain_decimal_value",
            "int_value",
            "code_value",
            "vat_side_value",
            "days_resource",
        ] {
            taken.extend(invoked(&text, mac));
        }
    }
    assert!(
        taken.len() > 30,
        "the invocations were not found: {taken:?}"
    );
    let known: BTreeSet<String> = MACRO_NEWTYPES
        .iter()
        .chain(MACRO_COMPOSITES)
        .map(|s| s.to_string())
        .collect();
    let missing: Vec<&String> = taken.difference(&known).collect();
    assert!(
        missing.is_empty(),
        "types of the macros of the field values not in this test: {missing:?} — add a line to \
         value_types_of_typed_are_laid_out_as_their_primitive and MACRO_NEWTYPES (or name it in \
         MACRO_COMPOSITES)"
    );
    let gone: Vec<&String> = known.difference(&taken).collect();
    assert!(gone.is_empty(), "types no macro takes any more: {gone:?}");
}
