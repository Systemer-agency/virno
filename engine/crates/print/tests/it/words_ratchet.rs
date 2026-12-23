//! There are no string forms of the amount in words, such as `amount_in_words(Amount, &str)` and
//! its variants. They took the currency apart from the amount, so a VAT in hryvnias printed with
//! the code of a currency account read «у т. ч. ПДВ 8 250 доларів США». The typed forms are
//! `words(CurAmount)` and `words_uah(Amount)` (`print::words`, `print::lang::words`). This test
//! keeps the names of the string forms out of the other crates, since a local copy of such a form
//! would bring the defect back.
//!
//! The count is textual (the name followed by `(`, comments included).

use std::path::{Path, PathBuf};

const STRING_FORMS: [&str; 8] = [
    "amount_in_words(",
    "amount_in_words_lower(",
    "amount_in_words_en(",
    "amount_in_words_lower_en(",
    "vat_in_words(",
    "vat_in_words_en(",
    "amount_words(",
    "amount_words_lower(",
];

fn sources(dir: &Path, skip: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            if name != "target" && path != skip {
                sources(&path, skip, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn the_string_forms_of_the_words_are_not_called() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates directory");
    let mut files = Vec::new();
    sources(crates, &crates.join("print"), &mut files);
    assert!(files.len() > 100, "the sources of the workspace are found");
    let calls: usize = files
        .iter()
        .map(|f| {
            let text = std::fs::read_to_string(f).unwrap_or_default();
            STRING_FORMS
                .iter()
                .map(|p| text.matches(p).count())
                .sum::<usize>()
        })
        .sum();
    assert_eq!(
        calls, 0,
        "викликів рядкових форм суми прописом поза print: {calls} — пишіть \
         `words::words(CurAmount)` / `words::words_uah(Amount)`"
    );
}
