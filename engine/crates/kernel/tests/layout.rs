//! Zero cost, checked formally: every value type of `kernel` with one field is
//! `#[repr(transparent)]` (the check `newtype-transparent` of `cargo xtask check-deps` rejects one
//! without it), and this test states the result. Each value type has the size and alignment of the
//! primitive under it, so it costs nothing over that primitive in a field, a vector or a call.
//!
//! A new value type of `kernel` gets a line here.

use std::mem::{align_of, size_of};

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

#[test]
fn value_types_are_laid_out_as_their_primitive() {
    use kernel::*;
    let wrong = laid_out_as!(
        // Numbers of a fixed scale and the values over a decimal.
        Amount => Decimal,
        Qty => Decimal,
        Price => Decimal,
        Rate => Decimal,
        Exact => Decimal,
        Percent => Decimal,
        Share => Decimal,
        Discount => Decimal,
        PayPercent => Decimal,
        VatCreditCoef => Decimal,
        DailyHours => Decimal,
        Hours => Decimal,
        FractionalDays => Decimal,
        StaffUnits => Decimal,
        AvgHeadcount => Decimal,
        Thousands => Decimal,
        PerDay => Exact,
        // whole numbers
        Days => i64,
        WorkingDays => i64,
        Months => u32,
        Year => i32,
        Month => u8,
        DayOfMonth => u8,
        // identifiers and codes
        Id => uuid::Uuid,
        Currency => [u8; 3],
        Edrpou => [u8; 8],
        Rnokpp => [u8; 10],
        Mfo => [u8; 6],
        Kved => [u8; 5],
        PostalCode => [u8; 5],
        Country => [u8; 2],
        Katottg => [u8; 19],
        DocNumber => String,
        Iban => String,
        Bic => String,
        // amounts of one meaning
        NetAmount => Amount,
        GrossAmount => Amount,
        WithheldTax => Amount,
        TransferredTax => Amount,
        TaxCost => Amount,
        BookCost => Amount,
        SumOfRounded<Amount> => Amount,
        SumOfRounded<Thousands> => Thousands,
        ContractPrice => PriceSide,
        // An input field: the niche of the value, as an `Option`.
        Entered<Amount> => Option<Amount>,
        Entered<Id> => Option<Id>,
    );
    assert!(
        wrong.is_empty(),
        "value types that cost more than their primitive:\n{}",
        wrong.join("\n")
    );
}
