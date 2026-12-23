//! Requisites of fictional companies and people with valid check digits (verified against the
//! validators of `kernel::requisites`):
//!
//! * ЄДРПОУ: the block `59xxxxxx`, not issued as far as we know **(unverified)**. It is `59`, five
//!   digits of the company number and the check digit by the Держстат method
//!   ([`kernel::requisites::edrpou_with_check`]);
//! * ІПН of a VAT payer (legal entity): the 7 digits of the ЄДРПОУ without its check digit, the
//!   region code `26`, the district code `59` and a 12th digit (Положення № 1130 розд. I п. 1.6).
//!   The algorithm of the 12th digit is not published and chekchek checks only the format, so the
//!   digit here is the weighted sum `11, 13, 17, …, 47 mod 11 mod 10` used in practice and by most
//!   of the story's codes, not a norm;
//! * РНОКПП: from the birth date and the sex ([`kernel::requisites::rnokpp_of`]);
//! * IBAN: a fictional bank code `30009x` with MOD 97 check digits
//!   ([`kernel::requisites::ua_iban`]).

use chrono::NaiveDate;

use super::super::rng::nth_of_permutation;
use super::people::Sex;

/// The number of companies with distinct ЄДРПОУ codes in one database.
pub const COMPANY_CODES: u32 = 100_000;

/// The ЄДРПОУ of the `n`-th company in the database (`59` + a permutation of `n` in five digits),
/// distinct for `n` below [`COMPANY_CODES`].
pub fn edrpou(n: u32) -> String {
    let serial = nth_of_permutation(u64::from(n), u64::from(COMPANY_CODES), &["demo.edrpou"]);
    // saturate: the demo: a serial below the count of codes fits u32
    let head = 5_900_000 + u32::try_from(serial).unwrap_or(0);
    // saturate: the demo: a code of the demo range always has its check digit
    kernel::requisites::edrpou_with_check(head).unwrap_or_default()
}

/// Weights of the 12th digit of the ІПН of a legal entity as used in practice (not a norm, see
/// the module documentation).
const IPN_WEIGHTS: [u32; 11] = [11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47];

/// The ІПН of a VAT payer with the ЄДРПОУ `edrpou` (see the module documentation); empty for a
/// code that is not 8 digits.
pub fn ipn(edrpou: &str) -> String {
    if edrpou.len() != 8 || !edrpou.bytes().all(|b| b.is_ascii_digit()) {
        return String::new();
    }
    let Some(first7) = edrpou.get(..7) else {
        return String::new();
    };
    let head = format!("{first7}2659");
    let sum: u32 = head
        .bytes()
        .zip(IPN_WEIGHTS)
        .map(|(b, w)| u32::from(b - b'0') * w)
        .sum();
    format!("{head}{}", sum % 11 % 10)
}

/// The IBAN of the `n`-th account in the database: the bank `30009x` (`x` = `n mod 10`) and the
/// account `00000 2600` + `n` in ten digits.
pub fn iban(n: u32) -> String {
    let bank = format!("30009{}", n % 10);
    let account = format!("000002600{n:010}");
    // saturate: the demo: an IBAN of the demo bank and account always forms
    kernel::requisites::ua_iban(&bank, &account).unwrap_or_default()
}

/// The РНОКПП of the `n`-th person in the database, born on `birth`. For `n` below
/// [`kernel::requisites::RNOKPP_SERIALS`] the serial is `n`, so two people with the same birth date
/// and sex never share a code.
pub fn rnokpp(birth: NaiveDate, n: u32, sex: Sex) -> String {
    let serial = n % kernel::requisites::RNOKPP_SERIALS;
    // saturate: the demo: an РНОКПП of a birth date in range always forms
    kernel::requisites::rnokpp_of(birth, serial, sex == Sex::Female).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::requisites::{check_edrpou, check_iban, check_rnokpp};
    use proptest::prelude::*;
    use std::collections::BTreeSet;

    #[test]
    fn the_story_ipn_digit() {
        // Four of the story's ІПН follow the weights (the trade company, the IT counterparties).
        for (edrpou, ipn_code) in [
            ("34554325", "345543226548"),
            ("44770022", "447700226594"),
            ("44770038", "447700326592"),
            ("41111115", "411111126591"),
        ] {
            let head = &ipn_code[..11];
            let sum: u32 = head
                .bytes()
                .zip(IPN_WEIGHTS)
                .map(|(b, w)| u32::from(b - b'0') * w)
                .sum();
            assert_eq!(&ipn_code[11..], (sum % 11 % 10).to_string(), "{ipn_code}");
            assert_eq!(&ipn_code[..7], &edrpou[..7]);
        }
        assert_eq!(ipn("5912345x"), "");
        let code = edrpou(0);
        assert_eq!(&ipn(&code)[..7], &code[..7]);
        assert_eq!(ipn(&code).len(), 12);
    }

    #[test]
    fn codes_of_the_first_companies_are_distinct_and_valid() {
        let codes: BTreeSet<String> = (0..5000).map(edrpou).collect();
        assert_eq!(codes.len(), 5000);
        for c in &codes {
            assert!(c.starts_with("59"), "{c}");
            assert_eq!(check_edrpou(c), Ok(()), "{c}");
        }
        let ibans: BTreeSet<String> = (0..5000).map(iban).collect();
        assert_eq!(ibans.len(), 5000);
    }

    proptest! {
        #[test]
        fn every_code_passes_the_validators(n in 0u32..COMPANY_CODES, days in 8000i64..40_000, female: bool) {
            prop_assert_eq!(check_edrpou(&edrpou(n)), Ok(()));
            prop_assert_eq!(check_iban(&iban(n)), Ok(()));
            let birth = NaiveDate::from_ymd_opt(1900, 1, 1).unwrap() + chrono::Duration::days(days);
            let sex = if female { Sex::Female } else { Sex::Male };
            let code = rnokpp(birth, n, sex);
            prop_assert_eq!(check_rnokpp(&code), Ok(()));
            prop_assert_eq!(kernel::requisites::rnokpp_birth_date(&code), Some(birth));
            prop_assert_eq!(kernel::requisites::rnokpp_is_female(&code), Some(female));
        }
    }
}
