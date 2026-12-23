//! A list of codes is declared once: an `enum` with `#[derive(CodeEnum)]` (or
//! `#[derive(FieldEnum)]`, which implements it too) is the only place its codes are written.
//! Everything else reads them from it: the `CHECK` of a column of a closed list ([`crate::table!`]
//! `codes(T)`), livr's `one_of`, the JSON Schema, the condition of a `NoDeleteWhen` guard
//! ([`crate::table::Mutability`]).
//!
//! **Closed and open lists.** A closed list (`#[code_enum(closed)]`: the status of a document, the
//! kind of an account, the state of a closed month, the category of an enterprise) is fixed by the
//! law or the model: its column is `codes(T)` with `CHECK (col IN (<CODES>))`. An open list grows
//! with the program (the kind of an entry, the action of a version, the state of a submission): it
//! has no `CHECK`, because SQLite cannot change a `CHECK` with `ALTER`, so a new value would mean
//! rebuilding one of the user's tables, often a large one. Its column is `open_codes(T)`: the
//! writer takes the `enum`, so only its values can be written, and a read rejects a code that is
//! not on the list ([`read`]). **A list is open unless the law or the model fixes it**: once the
//! format is frozen, a `CHECK` too many costs a rebuild. `codes(T)` of an open list and
//! `open_codes(T)` of a closed one do not compile ([`crate::table::Column::codes`]). A `check("…")`
//! that ties a column of an open list to another column names the values it speaks of and says
//! nothing about values to come.

/// A list of codes: the values of an `enum` without fields and the code each is stored as.
pub trait CodeEnum: Sized + Copy + 'static {
    /// All codes, in the order of the enum.
    const CODES: &'static [&'static str];
    /// Whether the list is closed, that is, fixed by the law or the model, so that its column has a
    /// `CHECK` of [`CodeEnum::CODES`].
    const CLOSED: bool;

    /// The code the value is stored as.
    fn code(self) -> &'static str;

    /// The value for a code; `None` if the code is not on the list.
    fn parse(code: &str) -> Option<Self>;

    /// The code as a parameter of SQL (`DocStatus::Posted.sql()`), never a literal in the text
    /// of a query (the lint `literal-codes`).
    fn sql(self) -> &'static str {
        self.code()
    }
}

/// Reads the value of the code stored in column `idx` of `row`. A code not on the list is a read
/// error, never a default value: the `CHECK` of a closed list keeps such a code out of the
/// database, and the writer of an open list takes the `enum`, so only a broken database has one.
pub fn read<T: CodeEnum>(row: &rusqlite::Row<'_>, idx: usize) -> rusqlite::Result<T> {
    let code: String = row.get(idx)?;
    T::parse(&code).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            idx,
            rusqlite::types::Type::Text,
            format!("код «{code}» не з переліку").into(),
        )
    })
}

pub use crate::table::{are_value_codes, is_value_code};

/// Whether `codes` has no code twice (the derives check it in a `const`).
#[doc(hidden)]
pub const fn unique_codes(codes: &[&str]) -> bool {
    let mut i = 0;
    while i < codes.len() {
        let mut j = i + 1;
        while j < codes.len() {
            if crate::table::same_str(codes[i], codes[j]) {
                return false;
            }
            j += 1;
        }
        i += 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_unique_or_not() {
        assert!(unique_codes(&["A", "P", "AP"]));
        assert!(!unique_codes(&["A", "P", "A"]));
    }

    #[test]
    fn a_value_code_is_upper_snake() {
        assert!(are_value_codes(&["A", "SET_LOCK", "ISO_8601"]));
        for code in ["", "set_lock", "Set", "_A", "1A", "A.B", "A-B", "Є"] {
            assert!(!is_value_code(code), "{code}");
        }
    }
}
