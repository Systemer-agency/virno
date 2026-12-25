//! The bound of a catalog's list imported from a text file (one card per line, CSV): each line gives
//! a card or a message in the answer, so a file of nothing but short wrong lines would answer with
//! millions of messages.

use crate::error::{Error, Result};

/// The most lines of a list. The largest official one, the classifier of professions ДК 003:2010,
/// has fewer than ten thousand.
const MAX_LINES: usize = 20_000;

/// Refuses the list `text` of the input field `field` when it has more than [`MAX_LINES`] lines.
pub fn check_length(field: &str, text: &str) -> Result<()> {
    if text.lines().nth(MAX_LINES).is_some() {
        return Err(Error::field(
            field,
            "У файлі понад 20 000 рядків — розділіть його на кілька файлів",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_too_many_lines_is_refused() {
        assert!(check_length("file", &"x\n".repeat(MAX_LINES)).is_ok());
        let e = check_length("file", &"\n".repeat(MAX_LINES + 1)).unwrap_err();
        assert!(e.to_string().contains("понад 20 000 рядків"), "{e}");
    }
}
