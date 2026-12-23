//! Small validators shared by the catalog types: digits, IBAN, e-mail, phone, branch codes,
//! periods of table rows. A КВЕД is not a format: it is a class of the classifier `kved`.

use serde_json::Value;

use crate::catalog::CatalogItem;
use crate::error::FieldError;
use crate::fields::{Fields, Row};
use crate::typed::FieldId;

/// An error of a data field of a card, bound to `data.<field>` as the save reports it.
pub fn data_error<T: ?Sized>(
    field: FieldId<T, impl Sized>,
    message: impl Into<String>,
) -> FieldError {
    FieldError::new(format!("data.{}", field.name()), message)
}

pub(super) fn digits(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

pub(crate) fn digits_n(s: &str, n: usize) -> bool {
    s.len() == n && digits(s)
}

/// Whether an IBAN passes the single IBAN policy (`kernel::requisites::check_iban`: ISO 13616, MOD
/// 97-10; a Ukrainian IBAN has 29 characters). Catalog types do not check it themselves, because
/// the platform does it for every field with the IBAN semantic; this is for code that reads IBANs
/// from outside (bank statements).
pub fn iban_is_valid(iban: &str) -> bool {
    kernel::requisites::check_iban(iban).is_ok()
}

pub(crate) fn email_ok(s: &str) -> bool {
    match s.split_once('@') {
        Some((user, domain)) => {
            !user.is_empty() && domain.contains('.') && !s.contains(char::is_whitespace)
        }
        None => false,
    }
}

pub(super) fn phone_ok(s: &str) -> bool {
    let n = s.chars().filter(char::is_ascii_digit).count();
    (7..=15).contains(&n)
        && s.chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '+' | ' ' | '-' | '(' | ')'))
}

/// The branch number of a VAT payer: digits only (Порядок заповнення ПН, наказ Мінфіну № 1307).
pub(super) fn branch_code_errors(item: &CatalogItem, errors: &mut Vec<FieldError>) {
    let code = match item.data.text_of("branchCode", "Номер філії платника ПДВ")
    {
        Ok(code) => code,
        Err(e) => {
            errors.push(FieldError::new("data.branchCode", e.to_string()));
            return;
        }
    };
    let code = code.trim();
    if !code.is_empty() && !(code.len() <= 6 && digits(code)) {
        errors.push(FieldError::new(
            "data.branchCode",
            "Номер філії має містити лише цифри (до 6)",
        ));
    }
}

/// Rows of a table stored in catalog data (an array of objects).
pub(crate) fn data_rows(data: &Row, key: &str) -> Vec<Row> {
    match data.get(key) {
        Some(Value::Array(a)) => a
            .iter()
            // saturate: a value that is no object has no fields to check
            .map(|v| v.as_object().cloned().unwrap_or_default())
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::organization::infer_org_kind;
    use super::*;
    use crate::accounting::people::person::passport_ok;

    #[test]
    fn iban_checksum() {
        assert!(iban_is_valid("UA213223130000026007233566001"));
        assert!(iban_is_valid("ua21 3223 1300 0002 6007 2335 6600 1"));
        assert!(!iban_is_valid("UA213223130000026007233566002"));
        assert!(!iban_is_valid("UA2132231300000260072335660"));
        assert!(iban_is_valid("DE89370400440532013000"));
        assert!(!iban_is_valid("short"));
    }

    #[test]
    fn small_validators() {
        assert!(email_ok("info@example.com"));
        assert!(!email_ok("info@example"));
        assert!(!email_ok("in fo@example.com"));
        assert!(phone_ok("+380 44 000 0000"));
        assert!(!phone_ok("12-34"));
        assert!(passport_ok("АА123456"));
        assert!(passport_ok("ЄІ123456"));
        assert!(passport_ok("123456789"));
        assert!(!passport_ok("AA123456")); // Latin letters
        assert!(!passport_ok("АА12345"));
        assert_eq!(infer_org_kind("1234567890"), "FOP");
        assert_eq!(infer_org_kind("12345678"), "LEGAL");
    }
}
