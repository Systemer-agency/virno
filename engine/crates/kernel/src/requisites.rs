//! Check digits of Ukrainian identification codes: the ЄДРПОУ code of a legal entity, the РНОКПП of
//! an individual and the IBAN of a bank account.
//!
//! These are pure functions. The engine reports a failed check digit of an ЄДРПОУ or РНОКПП as a
//! **warning**, never as an error: some real codes were issued before the current method, and the
//! accountant must be able to save what is printed on the registration documents.
//!
//! The IBAN is different: ISO 13616 / ISO 7064 MOD 97-10 defines its check digits for every IBAN
//! ever issued, and a bank does not execute a payment to an IBAN that fails them. So [`check_iban`]
//! is the **single IBAN policy** of the program: every field with the semantic `IBAN` (bank
//! accounts, counterparties, employees, budget accounts, the wizard) uses it with the same
//! strictness (an error) and the same texts ([`iban_problem`]).

use std::fmt;

/// Why the code failed the check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequisiteProblem {
    /// Wrong number of characters (expected length in the payload).
    Length(usize),
    /// Characters that are not allowed (only digits are; for an IBAN, Latin letters and digits).
    Characters,
    /// The check digit (checksum) does not match.
    CheckDigit,
    /// An IBAN that does not start with the `UA` country code.
    Country,
    /// Not an IBAN at all: it does not start with a country code (two Latin letters) and two
    /// check digits (an old 14-digit or 20-digit account number, a card number…).
    Structure,
    /// A foreign IBAN outside the lengths of ISO 13616 (15–34 characters).
    LengthRange,
}

impl fmt::Display for RequisiteProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RequisiteProblem::Length(n) => write!(
                f,
                "має містити {}",
                crate::words::counted(*n, ["символ", "символи", "символів"])
            ),
            RequisiteProblem::Characters => write!(f, "містить недопустимі символи"),
            RequisiteProblem::CheckDigit => write!(f, "контрольний розряд не збігається"),
            RequisiteProblem::Country => write!(f, "має починатися з коду країни UA"),
            RequisiteProblem::Structure => write!(
                f,
                "має починатися з коду країни (дві латинські літери, для України — UA) і двох \
                 контрольних цифр"
            ),
            RequisiteProblem::LengthRange => write!(
                f,
                "має містити від {IBAN_MIN_LEN} до {IBAN_MAX_LEN} символів (ISO 13616)"
            ),
        }
    }
}

fn digits_of(code: &str) -> Option<Vec<i64>> {
    code.chars()
        .map(|c| c.to_digit(10).map(i64::from))
        .collect()
}

fn weighted(digits: &[i64], weights: &[i64]) -> i64 {
    digits.iter().zip(weights).map(|(d, w)| d * w).sum()
}

/// Expected check digit (8th digit) of an ЄДРПОУ code given its first 7 digits.
///
/// Method of the Держстат register (ЄДРПОУ) (**unverified**
/// за методикою Держстату):
/// 1. weights `1..7` when the code is below 30 000 000 or above 60 000 000, otherwise
///    `7,1,2,3,4,5,6`;
/// 2. `r = Σ dᵢ·wᵢ mod 11`;
/// 3. when `r = 10`, every weight is increased by 2 and `r` is computed again;
/// 4. when it is 10 again, the check digit is 0.
#[must_use]
pub fn edrpou_check_digit(first7: &[i64; 7], code_value: u32) -> i64 {
    let base: [i64; 7] = if (30_000_000..=60_000_000).contains(&code_value) {
        [7, 1, 2, 3, 4, 5, 6]
    } else {
        [1, 2, 3, 4, 5, 6, 7]
    };
    let r = weighted(first7, &base) % 11;
    if r < 10 {
        return r;
    }
    let second: Vec<i64> = base.iter().map(|w| w + 2).collect();
    let r = weighted(first7, &second) % 11;
    if r < 10 { r } else { 0 }
}

/// Checks an 8-digit ЄДРПОУ code (format and check digit).
pub fn check_edrpou(code: &str) -> Result<(), RequisiteProblem> {
    let code = code.trim();
    let d = digits_of(code).ok_or(RequisiteProblem::Characters)?;
    if d.len() != 8 {
        return Err(RequisiteProblem::Length(8));
    }
    let value: u32 = code.parse().map_err(|_| RequisiteProblem::Characters)?;
    let first7: [i64; 7] = [d[0], d[1], d[2], d[3], d[4], d[5], d[6]];
    if edrpou_check_digit(&first7, value) == d[7] {
        Ok(())
    } else {
        Err(RequisiteProblem::CheckDigit)
    }
}

/// Weights of the first nine digits of a РНОКПП.
const RNOKPP_WEIGHTS: [i64; 9] = [-1, 5, 7, 9, 4, 6, 10, 5, 7];

/// Expected 10th (check) digit of a РНОКПП given its first nine digits:
/// `((Σ dᵢ·wᵢ) mod 11) mod 10` with the **Euclidean** remainder, because the weighted sum can
/// be negative (`-3 % 11` is `-3` in Rust, hence `rem_euclid`).
#[must_use]
pub fn rnokpp_check_digit(first9: &[i64; 9]) -> i64 {
    weighted(first9, &RNOKPP_WEIGHTS).rem_euclid(11) % 10
}

/// Checks a 10-digit РНОКПП (format and check digit).
pub fn check_rnokpp(code: &str) -> Result<(), RequisiteProblem> {
    let d = digits_of(code.trim()).ok_or(RequisiteProblem::Characters)?;
    if d.len() != 10 {
        return Err(RequisiteProblem::Length(10));
    }
    let first9: [i64; 9] = [d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7], d[8]];
    if rnokpp_check_digit(&first9) == d[9] {
        Ok(())
    } else {
        Err(RequisiteProblem::CheckDigit)
    }
}

/// The digits of `value` in `width` places (leading zeros), or `None` when it does not fit.
fn fixed_digits(value: u64, width: usize) -> Option<Vec<i64>> {
    let text = format!("{value:0width$}");
    (text.len() == width).then(|| text.bytes().map(|b| i64::from(b - b'0')).collect())
}

/// The ЄДРПОУ code that starts with the seven digits `head` (below 10 000 000), completed with its
/// check digit ([`edrpou_check_digit`]); `None` for a longer head. [`check_edrpou`] accepts every
/// code this returns (both choose the weights by the full value).
#[must_use]
pub fn edrpou_with_check(head: u32) -> Option<String> {
    let d = fixed_digits(u64::from(head), 7)?;
    let first7: [i64; 7] = [d[0], d[1], d[2], d[3], d[4], d[5], d[6]];
    // The weight range depends on the whole code, so the right digit is the one consistent with the
    // range of the code it completes (the head 6 000 000 straddles 60 000 000).
    let check = (0..10u32).find(|&c| edrpou_check_digit(&first7, head * 10 + c) == i64::from(c))?;
    Some(format!("{head:07}{check}"))
}

/// The РНОКПП that starts with the nine digits `head` (below 1 000 000 000), completed with its
/// check digit ([`rnokpp_check_digit`]).
#[must_use]
pub fn rnokpp_with_check(head: u32) -> Option<String> {
    let d = fixed_digits(u64::from(head), 9)?;
    let first9: [i64; 9] = [d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7], d[8]];
    Some(format!("{head:09}{}", rnokpp_check_digit(&first9)))
}

/// The day the first five digits of a РНОКПП count from: 31.12.1899 (01.01.1900 is `00001`).
const RNOKPP_EPOCH: chrono::NaiveDate = crate::date!(1899, 12, 31);

/// Distinct serials of one birth date and sex in [`rnokpp_of`].
pub const RNOKPP_SERIALS: u32 = 5_000;

/// A РНОКПП built by the convention of the ДПС register: the first five digits are the days from
/// 31.12.1899 to the birth date, digits 6–9 are a serial whose last digit (the 9th of the code) is
/// odd for a man and even for a woman, and the 10th is the check digit. `serial` (below
/// [`RNOKPP_SERIALS`]) gives digits 6–8 (`serial mod 1000`) and selects the 9th within its parity,
/// so two serials with the same date and sex never give the same code. Returns `None` for a birth
/// date outside 01.01.1900 – the day 99 999 (2173).
#[must_use]
pub fn rnokpp_of(birth: chrono::NaiveDate, serial: u32, female: bool) -> Option<String> {
    if serial >= RNOKPP_SERIALS {
        return None;
    }
    let days = u32::try_from((birth - RNOKPP_EPOCH).num_days()).ok()?;
    if !(1..=99_999).contains(&days) {
        return None;
    }
    let ninth = 2 * (serial / 1000) + u32::from(!female);
    rnokpp_with_check(days * 10_000 + (serial % 1000) * 10 + ninth)
}

/// The birth date a РНОКПП encodes (its first five digits, [`rnokpp_of`]); `None` for a value
/// that is not ten digits or encodes day 0.
#[must_use]
pub fn rnokpp_birth_date(code: &str) -> Option<chrono::NaiveDate> {
    let code = code.trim();
    if code.len() != 10 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Ten ASCII digits: the first five are a boundary of a character.
    let days: u32 = code.get(..5)?.parse().ok()?;
    (days > 0).then(|| crate::dates::add_days(RNOKPP_EPOCH, i64::from(days)))
}

/// Whether a РНОКПП belongs to a woman, by its 9th digit (even for a woman, odd for a man); `None`
/// for a value that is not ten digits.
pub fn rnokpp_is_female(code: &str) -> Option<bool> {
    let b = code.trim().as_bytes();
    (b.len() == 10 && b.iter().all(u8::is_ascii_digit)).then(|| (b[8] - b'0').is_multiple_of(2))
}

/// A Ukrainian IBAN for the 6-digit bank code `bank` and the 19-digit account `account`, with check
/// digits computed by ISO 7064 MOD 97-10 (`98 − remainder of BBAN·"UA00"`). Returns `None` when the
/// parts are not digits of these lengths. [`check_iban`] accepts every IBAN this returns.
#[must_use]
pub fn ua_iban(bank: &str, account: &str) -> Option<String> {
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(bank, 6) || !digits(account, 19) {
        return None;
    }
    let rem = iban_mod97(&format!("UA00{bank}{account}"))?;
    Some(format!("UA{:02}{bank}{account}", 98 - rem))
}

/// Length of a Ukrainian IBAN (`UA` + 2 check digits + 6-digit МФО + 19-digit account).
pub const UA_IBAN_LEN: usize = 29;

/// IBAN without spaces, in upper case.
#[must_use]
pub fn normalize_iban(iban: &str) -> String {
    iban.chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_uppercase()
}

/// ISO 13616 / ISO 7064 MOD 97-10 remainder of an IBAN: the country code and check digits are
/// moved to the end, letters become numbers (`A = 10` … `Z = 35`). A valid IBAN gives 1.
/// `None` for characters other than Latin letters and digits.
#[must_use]
pub fn iban_mod97(iban: &str) -> Option<u32> {
    let s = normalize_iban(iban);
    if s.len() < 4 || !s.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    // Latin letters and digits only: byte 4 is a boundary of a character
    let (head, tail) = s.split_at_checked(4)?;
    let rearranged = format!("{tail}{head}");
    let mut rem: u32 = 0;
    for c in rearranged.chars() {
        let v = c.to_digit(36)?;
        rem = if v >= 10 {
            (rem * 100 + v) % 97
        } else {
            (rem * 10 + v) % 97
        };
    }
    Some(rem)
}

/// Shortest and longest IBAN of ISO 13616 (Norway 15, Saint Lucia 32; the standard allows 34).
pub const IBAN_MIN_LEN: usize = 15;
/// See [`IBAN_MIN_LEN`].
pub const IBAN_MAX_LEN: usize = 34;

/// The IBAN check used everywhere in the program (ISO 13616, ISO 7064 MOD 97-10), ignoring spaces
/// and letter case:
/// 1. only Latin letters and digits;
/// 2. a country code (two letters) and two check digits;
/// 3. a Ukrainian IBAN (`UA`) has exactly 29 characters, `UA` and 27 digits (постанова Правління
///    НБУ від 28.12.2018 № 162 «Про впровадження міжнародного номера банківського рахунку (IBAN) в
///    Україні», ДСТУ-Н 7167:2010 — **unverified:** реквізити); an IBAN of another country has 15–34
///    characters (the program does not store the lengths of the national registers);
/// 4. the MOD 97 remainder is 1.
///
/// The empty value is not checked here: the field decides whether an IBAN is required.
pub fn check_iban(iban: &str) -> Result<(), RequisiteProblem> {
    let s = normalize_iban(iban);
    if !s.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(RequisiteProblem::Characters);
    }
    let b = s.as_bytes();
    if b.len() < 4
        || !b[..2].iter().all(u8::is_ascii_uppercase)
        || !b[2..4].iter().all(u8::is_ascii_digit)
    {
        return Err(RequisiteProblem::Structure);
    }
    if let Some(tail) = s.strip_prefix("UA") {
        if s.len() != UA_IBAN_LEN {
            return Err(RequisiteProblem::Length(UA_IBAN_LEN));
        }
        if !tail.chars().all(|c| c.is_ascii_digit()) {
            return Err(RequisiteProblem::Characters);
        }
    } else if !(IBAN_MIN_LEN..=IBAN_MAX_LEN).contains(&s.len()) {
        return Err(RequisiteProblem::LengthRange);
    }
    match iban_mod97(&s) {
        Some(1) => Ok(()),
        _ => Err(RequisiteProblem::CheckDigit),
    }
}

/// An IBAN in groups of four characters, as banks print it (`UA21 3223 1300 …`).
#[must_use]
pub fn group_iban(iban: &str) -> String {
    let s = normalize_iban(iban);
    let chars: Vec<char> = s.chars().collect();
    chars
        .chunks(4)
        .map(|c| c.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

/// «1 знак», «2 знаки», «5 знаків».
fn signs(n: usize) -> String {
    crate::words::counted(n, ["знак", "знаки", "знаків"])
}

/// Describes in Ukrainian what is wrong with an IBAN and names the value (starts in lower case, to
/// follow «Поле «IBAN»: »); `None` when [`check_iban`] passes or the value is empty. The engine,
/// the LIVR rule `iban` of the API and the client all give the same texts.
#[must_use]
pub fn iban_problem(iban: &str) -> Option<String> {
    if iban.trim().is_empty() {
        return None;
    }
    let shown = group_iban(iban);
    let len = signs(normalize_iban(iban).chars().count());
    let problem = check_iban(iban).err()?;
    Some(match problem {
        RequisiteProblem::Structure => format!(
            "«{shown}» не є номером IBAN: IBAN {problem}; український IBAN — 29 знаків, \
             наприклад UA21 3223 1300 0002 6007 2335 6600 1"
        ),
        RequisiteProblem::Length(n) => format!(
            "IBAN «{shown}» містить {len}, а IBAN українського банку — {n} знаків (UA і 27 цифр)"
        ),
        RequisiteProblem::LengthRange => format!("IBAN «{shown}» містить {len}, а {problem}"),
        RequisiteProblem::CheckDigit => format!(
            "IBAN «{shown}»: контрольна сума не збігається (ISO 13616, mod 97) — перевірте цифри"
        ),
        RequisiteProblem::Characters => format!(
            "IBAN «{shown}» містить недопустимі символи: лише латинські літери й цифри (UA і 27 \
             цифр)"
        ),
        RequisiteProblem::Country => format!("IBAN «{shown}» {problem}"),
    })
}

/// The 6-digit МФО (bank code) of a Ukrainian IBAN: characters 5–10, when they are six digits. The
/// text does not have to pass [`check_iban`] (a wrong check digit still names the bank). It is read
/// by bytes and never panics: a Cyrillic «О» typed instead of a zero, or any other letter, gives
/// `None` ([`crate::Iban::mfo`] does the same for a parsed IBAN).
pub fn iban_bank_code(iban: &str) -> Option<String> {
    let s = normalize_iban(iban);
    if s.len() != UA_IBAN_LEN || !s.starts_with("UA") {
        return None;
    }
    s.get(4..10)
        .filter(|mfo| mfo.bytes().all(|b| b.is_ascii_digit()))
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    // ЄДРПОУ examples; Σ and r are computed by hand.
    #[test]
    fn edrpou_examples() {
        // 1·1+4·2+3·3+6·4+0·5+5·6+7·7 = 121, 121 mod 11 = 0 → 8th digit 0
        assert_eq!(check_edrpou("14360570"), Ok(()));
        // 3·4+2·5+1·6 = 28 → 6
        assert_eq!(check_edrpou("00032106"), Ok(()));
        // 30..60 mln, weights 7,1,…: 93 mod 11 = 5 → 34554325, not …1
        assert_eq!(check_edrpou("34554321"), Err(RequisiteProblem::CheckDigit));
        assert_eq!(check_edrpou("34554325"), Ok(()));
        // Exactly 30 000 000 is the middle range: 3·7 = 21 → 10; weights 9,3,…: 27 → 5.
        assert_eq!(check_edrpou("30000005"), Ok(()));
        // 4·7+8·6 = 76 → 10; weights 9,3,4,5,6,7,8: 36+64 = 100 → 1
        assert_eq!(check_edrpou("40000081"), Ok(()));
        assert_eq!(check_edrpou("1436057"), Err(RequisiteProblem::Length(8)));
        assert_eq!(check_edrpou("1436057A"), Err(RequisiteProblem::Characters));
        assert_eq!(check_edrpou(" 14360570 "), Ok(()));
    }

    // Corrected fictitious demo codes all pass.
    #[test]
    fn corrected_demo_codes_are_valid() {
        for code in [
            "34554325", "43997005", "46666660", "41111115", "45555551", "42222224", "44444442",
            "43333333",
        ] {
            assert_eq!(check_edrpou(code), Ok(()), "{code}");
        }
        for code in [
            "43997001", "46666666", "41111111", "45555555", "42222222", "44444444",
        ] {
            assert_eq!(
                check_edrpou(code),
                Err(RequisiteProblem::CheckDigit),
                "{code}"
            );
        }
    }

    #[test]
    fn rnokpp_examples() {
        // −3+5+7+9+4+6+10+5+7 = 50, 50 mod 11 = 6 → 3111111116
        assert_eq!(
            check_rnokpp("3111111111"),
            Err(RequisiteProblem::CheckDigit)
        );
        assert_eq!(check_rnokpp("3111111116"), Ok(()));
        // Σ = −3: (−3).rem_euclid(11) = 8 → 3000000008 (a plain `%` would give −3)
        assert_eq!(check_rnokpp("3000000008"), Ok(()));
        assert_eq!(rnokpp_check_digit(&[3, 0, 0, 0, 0, 0, 0, 0, 0]), 8);
        // −1+10+21+36+20+36+70+40+63 = 295, 295 mod 11 = 9
        assert_eq!(check_rnokpp("1234567899"), Ok(()));
        assert_eq!(check_rnokpp("123456789"), Err(RequisiteProblem::Length(10)));
    }

    #[test]
    fn iban_examples() {
        assert_eq!(check_iban("UA173000010000026007000000001"), Ok(()));
        assert_eq!(check_iban("UA253220010000026000052612345"), Ok(()));
        assert_eq!(check_iban("ua17 3000 0100 0002 6007 0000 0000 1"), Ok(()));
        assert_eq!(
            check_iban("UA183000010000026007000000001"),
            Err(RequisiteProblem::CheckDigit)
        );
        assert_eq!(
            check_iban("UA17300001000002600700000000"),
            Err(RequisiteProblem::Length(29))
        );
        assert_eq!(iban_mod97("UA173000010000026007000000001"), Some(1));
        assert_eq!(
            iban_bank_code("UA173000010000026007000000001").as_deref(),
            Some("300001")
        );
        assert_eq!(iban_bank_code("UA17"), None);
        // 29 bytes with a Cyrillic letter (two bytes) across the byte 4 or the byte 10: no
        // МФО, and no panic inside the letter (it was `&s[4..10]`)
        let cyrillic_o = format!("UA3\u{41e}{}", "0".repeat(24));
        assert_eq!(cyrillic_o.len(), UA_IBAN_LEN);
        assert_eq!(iban_bank_code(&cyrillic_o), None);
        let in_the_mfo = format!("UA2132231\u{41e}{}", "0".repeat(18));
        assert_eq!(in_the_mfo.len(), UA_IBAN_LEN);
        assert_eq!(iban_bank_code(&in_the_mfo), None);
        assert_eq!(iban_mod97(&cyrillic_o), None);
    }

    #[test]
    fn one_iban_policy() {
        // Valid Ukrainian and foreign IBANs, typed in groups or in lower case.
        assert_eq!(check_iban("UA213223130000026007233566001"), Ok(()));
        assert_eq!(check_iban("ua21 3223 1300 0002 6007 2335 6600 1"), Ok(()));
        assert_eq!(check_iban("UA903052992990004149123456789"), Ok(()));
        assert_eq!(check_iban("DE89370400440532013000"), Ok(()));
        // The 20-digit old account number.
        assert_eq!(
            check_iban("26000000012345678901"),
            Err(RequisiteProblem::Structure)
        );
        assert_eq!(
            check_iban("UA213223130000026007233566002"),
            Err(RequisiteProblem::CheckDigit)
        );
        assert_eq!(
            check_iban("UA0000026007233566001"),
            Err(RequisiteProblem::Length(29))
        );
        assert_eq!(check_iban("DE8937"), Err(RequisiteProblem::LengthRange));
        assert_eq!(
            check_iban("UA21-3223-1300"),
            Err(RequisiteProblem::Characters)
        );
        assert_eq!(
            check_iban("UA2132231300000260072335660AB"),
            Err(RequisiteProblem::Characters)
        );
    }

    #[test]
    fn iban_texts_name_the_value() {
        assert_eq!(iban_problem("UA213223130000026007233566001"), None);
        assert_eq!(iban_problem(" "), None);
        let t = iban_problem("26000000012345678901").unwrap();
        assert!(
            t.contains("«2600 0000 0123 4567 8901» не є номером IBAN"),
            "{t}"
        );
        let t = iban_problem("UA213223130000026007233566002").unwrap();
        assert_eq!(
            t,
            "IBAN «UA21 3223 1300 0002 6007 2335 6600 2»: контрольна сума не збігається \
             (ISO 13616, mod 97) — перевірте цифри"
        );
        let t = iban_problem("UA0000026007233566001").unwrap();
        assert!(
            t.contains("містить 21 знак, а IBAN українського банку — 29 знаків"),
            "{t}"
        );
        assert_eq!(signs(22), "22 знаки");
        assert_eq!(signs(12), "12 знаків");
    }

    #[test]
    fn completed_codes() {
        // The heads of 34554325 (the middle range), 14360570 and 30000005.
        assert_eq!(edrpou_with_check(3_455_432).as_deref(), Some("34554325"));
        assert_eq!(edrpou_with_check(1_436_057).as_deref(), Some("14360570"));
        assert_eq!(edrpou_with_check(3_000_000).as_deref(), Some("30000005"));
        assert_eq!(edrpou_with_check(10_000_000), None);
        // 311111111 → 3111111116, 300000000 → 3000000008 (rnokpp_examples)
        assert_eq!(
            rnokpp_with_check(311_111_111).as_deref(),
            Some("3111111116")
        );
        assert_eq!(
            rnokpp_with_check(300_000_000).as_deref(),
            Some("3000000008")
        );
        assert_eq!(rnokpp_with_check(1_000_000_000), None);
        // UA21 3223 1300 0002 6007 2335 6600 1 (one_iban_policy)
        assert_eq!(
            ua_iban("322313", "0000026007233566001").as_deref(),
            Some("UA213223130000026007233566001")
        );
        assert_eq!(ua_iban("32231", "0000026007233566001"), None);
        assert_eq!(ua_iban("322313", "000002600723356600x"), None);
    }

    #[test]
    fn rnokpp_by_birth_date_and_sex() {
        let d = |y, m, day| chrono::NaiveDate::from_ymd_opt(y, m, day).unwrap();
        // 01.01.1900 is day 1; 01.01.1985 is day 31 047 (85 years from 1900, 21 of them leap:
        // 85·365 + 21 = 31 046 days after 01.01.1900)
        assert_eq!(rnokpp_of(d(1900, 1, 1), 0, false).unwrap()[..5], *"00001");
        let man = rnokpp_of(d(1985, 1, 1), 123, false).unwrap();
        assert_eq!(&man[..9], "310471231");
        assert_eq!(check_rnokpp(&man), Ok(()));
        assert_eq!(rnokpp_birth_date(&man), Some(d(1985, 1, 1)));
        assert_eq!(rnokpp_is_female(&man), Some(false));
        let woman = rnokpp_of(d(1985, 1, 1), 1123, true).unwrap();
        assert_eq!(&woman[..9], "310471232");
        assert_eq!(rnokpp_is_female(&woman), Some(true));
        // The demo staff codes follow the same convention (Бондаренко Олег: odd 9th digit, Шевченко
        // Марія: even).
        assert_eq!(rnokpp_is_female("3010000010"), Some(false));
        assert_eq!(rnokpp_is_female("3010000027"), Some(true));
        assert_eq!(rnokpp_of(d(1899, 12, 31), 0, true), None);
        assert_eq!(rnokpp_of(d(1985, 1, 1), RNOKPP_SERIALS, true), None);
        assert_eq!(rnokpp_birth_date("0000012345"), None);
        assert_eq!(rnokpp_is_female("31048"), None);
    }

    proptest! {
        // A Ukrainian value of 29 characters passes the check exactly when MOD 97 gives 1.
        #[test]
        fn one_policy_on_ua_values_is_mod97(tail in "[0-9]{27}") {
            let iban = format!("UA{tail}");
            prop_assert_eq!(check_iban(&iban).is_ok(), iban_mod97(&iban) == Some(1));
        }

        // Any 7 leading digits completed with the computed digit form a valid code, and
        // every other last digit is rejected.
        #[test]
        fn edrpou_completion(n in 0u32..10_000_000) {
            // 60 000 000 is the only 7-digit head whose codes fall into two weight ranges
            prop_assume!(n != 6_000_000);
            let head = format!("{n:07}");
            let d: Vec<i64> = head.chars().map(|c| i64::from(c.to_digit(10).unwrap())).collect();
            let first7 = [d[0], d[1], d[2], d[3], d[4], d[5], d[6]];
            let approx: u32 = n * 10;
            let check = edrpou_check_digit(&first7, approx);
            // The range depends on the full 8-digit value; n*10 and n*10+9 are in the same range.
            prop_assert_eq!(check_edrpou(&format!("{head}{check}")), Ok(()));
            for other in (0..10).filter(|x| *x != check) {
                prop_assert_eq!(check_edrpou(&format!("{head}{other}")), Err(RequisiteProblem::CheckDigit));
            }
        }

        #[test]
        fn rnokpp_completion(n in 0u64..1_000_000_000) {
            let head = format!("{n:09}");
            let d: Vec<i64> = head.chars().map(|c| i64::from(c.to_digit(10).unwrap())).collect();
            let check = rnokpp_check_digit(&[d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7], d[8]]);
            prop_assert!((0..10).contains(&check));
            prop_assert_eq!(check_rnokpp(&format!("{head}{check}")), Ok(()));
        }

        // Every completed code passes the validator, for any head.
        #[test]
        fn completions_pass_the_validators(head in 0u32..10_000_000, head9 in 0u32..1_000_000_000) {
            prop_assert_eq!(check_edrpou(&edrpou_with_check(head).unwrap()), Ok(()));
            prop_assert_eq!(check_rnokpp(&rnokpp_with_check(head9).unwrap()), Ok(()));
        }

        // A РНОКПП built from a birth date and a sex is valid and gives both back, and two serials
        // with the same date and sex give two different codes.
        #[test]
        fn rnokpp_of_round_trips(days in 1i64..60_000, serial in 0u32..RNOKPP_SERIALS, other in 0u32..RNOKPP_SERIALS, female: bool) {
            let birth = RNOKPP_EPOCH + chrono::Duration::days(days);
            let code = rnokpp_of(birth, serial, female).unwrap();
            prop_assert_eq!(check_rnokpp(&code), Ok(()));
            prop_assert_eq!(rnokpp_birth_date(&code), Some(birth));
            prop_assert_eq!(rnokpp_is_female(&code), Some(female));
            if other != serial {
                prop_assert_ne!(rnokpp_of(birth, other, female).unwrap(), code);
            }
        }

        #[test]
        fn ua_iban_passes_the_one_policy(bank in "[0-9]{6}", account in "[0-9]{19}") {
            let iban = ua_iban(&bank, &account).unwrap();
            prop_assert_eq!(check_iban(&iban), Ok(()));
            prop_assert_eq!(iban_bank_code(&iban), Some(bank));
        }

        // Changing one digit of a valid IBAN always breaks MOD 97.
        #[test]
        fn iban_single_digit_change(pos in 4usize..29, delta in 1u32..10) {
            let good = "UA173000010000026007000000001";
            let mut chars: Vec<char> = good.chars().collect();
            let d = chars[pos].to_digit(10).unwrap();
            chars[pos] = char::from_digit((d + delta) % 10, 10).unwrap();
            let bad: String = chars.into_iter().collect();
            prop_assert_eq!(check_iban(&bad), Err(RequisiteProblem::CheckDigit));
        }
    }
}
