//! Makes a Ukrainian noun agree with the number before it: «1 новий файл», «22 нові файли», «25
//! нових файлів». Every user-visible text uses this function. `kernel` re-exports the crate as
//! `kernel::words`.
//!
//! The grammar of cardinal numerals:
//!
//! * after 1 and numbers ending in 1 (21, 101, but not 11, 111): nominative singular;
//! * after 2, 3, 4 and numbers ending in them (22–24, 102, but not 12–14, 112–114): nominative
//!   plural. An adjective is nominative plural too («два нові файли»); the genitive «нових» is also
//!   correct Ukrainian but is not used here;
//! * after 0, 5–20 and numbers ending in 0, 5–9 or 11–14: genitive plural.
#![deny(clippy::fn_params_excessive_bools, clippy::struct_excessive_bools)]

/// A whole number that a noun agrees with: any unsigned or signed integer, so a count of rows
/// (`usize`), of days (`i64`) or of digits (`u8`) is passed as it is, without an `as` that could
/// truncate it. A negative number agrees by its absolute value («−2 дні», «−5 днів»).
pub trait Count: Copy + std::fmt::Display {
    /// The absolute value (what the agreement depends on).
    fn magnitude(self) -> u128;
}

macro_rules! count_unsigned {
    ($($t:ty),*) => {$(
        impl Count for $t {
            fn magnitude(self) -> u128 {
                u128::from(self)
            }
        }
    )*};
}

macro_rules! count_signed {
    ($($t:ty),*) => {$(
        impl Count for $t {
            fn magnitude(self) -> u128 {
                u128::from(self.unsigned_abs())
            }
        }
    )*};
}

count_unsigned!(u8, u16, u32, u64, u128);
count_signed!(i8, i16, i32, i64, i128);

impl Count for usize {
    fn magnitude(self) -> u128 {
        // saturate: `usize` is at most 64 bits on every Rust target
        u128::try_from(self).unwrap_or(u128::MAX)
    }
}

impl Count for isize {
    fn magnitude(self) -> u128 {
        self.unsigned_abs().magnitude()
    }
}

/// The form of a noun (or of an «adjective + noun» phrase) that follows the number `n`:
/// `forms = [one, few, many]`, where 1, 21 → one; 2–4, 22–24 → few; 0, 5–20, 25… → many.
pub fn plural(n: impl Count, forms: [&str; 3]) -> &str {
    let n = n.magnitude();
    if (11..=14).contains(&(n % 100)) {
        return forms[2];
    }
    match n % 10 {
        1 => forms[0],
        2..=4 => forms[1],
        _ => forms[2],
    }
}

/// The number and the noun agreed with it: `counted(22, ["новий файл", "нові файли",
/// "нових файлів"])` → «22 нові файли».
#[must_use]
pub fn counted(n: impl Count, forms: [&str; 3]) -> String {
    format!("{n} {}", plural(n, forms))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 3] = ["новий файл", "нові файли", "нових файлів"];

    #[test]
    fn agreement_by_the_last_digits() {
        let cases = [
            (0, "нових файлів"),
            (1, "новий файл"),
            (2, "нові файли"),
            (4, "нові файли"),
            (5, "нових файлів"),
            (11, "нових файлів"),
            (12, "нових файлів"),
            (14, "нових файлів"),
            (21, "новий файл"),
            (22, "нові файли"),
            (25, "нових файлів"),
            (101, "новий файл"),
            (104, "нові файли"),
            (111, "нових файлів"),
            (112, "нових файлів"),
            (121, "новий файл"),
        ];
        for (n, want) in cases {
            assert_eq!(plural(n, FILES), want, "{n}");
        }
    }

    #[test]
    fn counted_puts_the_number_first() {
        assert_eq!(counted(22, FILES), "22 нові файли");
        assert_eq!(counted(1, ["рядок", "рядки", "рядків"]), "1 рядок");
        assert_eq!(counted(111, ["день", "дні", "днів"]), "111 днів");
    }

    #[test]
    fn every_integer_type_is_a_count() {
        let days = ["день", "дні", "днів"];
        assert_eq!(counted(3usize, days), "3 дні");
        assert_eq!(counted(21u8, days), "21 день");
        assert_eq!(counted(-2i64, days), "-2 дні");
        assert_eq!(counted(-11i32, days), "-11 днів");
        assert_eq!(counted(i64::MIN, days), "-9223372036854775808 днів");
        assert_eq!(counted(u64::MAX, days), "18446744073709551615 днів");
    }
}
