//! Warnings about identification codes: the check digits of ЄДРПОУ, РНОКПП and ІПН. The rules are
//! pure functions of [`kernel::requisites`]; this module turns them into Ukrainian texts addressed
//! to the accountant.
//!
//! A failed check digit is a **warning**: the object is saved as entered, and the API returns
//! `warnings: [{field, message}]` next to it (catalog items, documents, `org.requisites.validate`,
//! `org.create`). Wrong formats (letters, wrong length) are still errors of the catalog types.
//!
//! The IBAN is not a warning: a wrong one is an **error** under the shared IBAN policy
//! (`kernel::requisites::check_iban`, ISO 13616) in every field with the semantic `IBAN`. The
//! platform checks it for every catalog and document, and so does the LIVR rule `iban` of the API
//! ([`iban_message`] is its text).

use kernel::requisites::{self, RequisiteProblem};
use serde::Deserialize;

use crate::meta::FieldCheck;
use crate::notice::{EngineRecordNotice, Notice};

/// What is wrong with a code; it selects the question in the notice catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Problem {
    /// The check digit does not match the other digits.
    CheckDigit,
    /// A wrong number of digits (or a character that is not a digit).
    Format,
}

impl Problem {
    fn of(p: &RequisiteProblem) -> Self {
        match p {
            RequisiteProblem::CheckDigit => Problem::CheckDigit,
            RequisiteProblem::Length(_)
            | RequisiteProblem::Characters
            | RequisiteProblem::Country
            | RequisiteProblem::Structure
            | RequisiteProblem::LengthRange => Problem::Format,
        }
    }

    fn notice(self, message: String) -> Notice {
        let code = match self {
            Problem::CheckDigit => EngineRecordNotice::RequisiteCheckDigit,
            Problem::Format => EngineRecordNotice::RequisiteFormat,
        };
        Notice::new(code, message)
    }
}

fn edrpou_problem(code: &str) -> Option<(Problem, String)> {
    let code = code.trim();
    if code.is_empty() {
        return None;
    }
    let p = Problem::of(&requisites::check_edrpou(code).err()?);
    let text = match p {
        Problem::CheckDigit => {
            format!("Код ЄДРПОУ {code}: контрольний розряд не збігається — перевірте код")
        }
        Problem::Format => format!("Код ЄДРПОУ {code} має містити 8 цифр"),
    };
    Some((p, text))
}

fn rnokpp_problem(code: &str) -> Option<(Problem, String)> {
    let code = code.trim();
    if code.is_empty() {
        return None;
    }
    let p = Problem::of(&requisites::check_rnokpp(code).err()?);
    let text = match p {
        Problem::CheckDigit => {
            format!("РНОКПП {code}: контрольний розряд не збігається — перевірте код")
        }
        Problem::Format => format!("РНОКПП {code} має містити 10 цифр"),
    };
    Some((p, text))
}

fn edrpou_or_rnokpp_problem(code: &str) -> Option<(Problem, String)> {
    let c = code.trim();
    match c.len() {
        0 => None,
        10 => rnokpp_problem(c),
        8 => edrpou_problem(c),
        _ => Some((
            Problem::Format,
            format!("Код {c}: очікується 8 цифр ЄДРПОУ або 10 цифр РНОКПП"),
        )),
    }
}

/// The ІПН of a VAT payer: 12 digits for a legal entity, 10 for a ФОП (the РНОКПП; its check
/// digit is verified). The check digit of the 12-digit ІПН is not published, so only the format
/// is checked.
fn ipn_problem(ipn: &str) -> Option<(Problem, String)> {
    let c = ipn.trim();
    if c.is_empty() {
        return None;
    }
    if !c.chars().all(|ch| ch.is_ascii_digit()) || !(c.len() == 12 || c.len() == 10) {
        return Some((
            Problem::Format,
            format!("ІПН {c}: очікується 12 цифр (юридична особа) або 10 цифр (ФОП)"),
        ));
    }
    if c.len() == 10 {
        return rnokpp_problem(c).map(|(p, m)| (p, format!("ІПН ФОП (РНОКПП): {m}")));
    }
    None
}

fn problem(check: FieldCheck, value: &str) -> Option<(Problem, String)> {
    match check {
        FieldCheck::Edrpou => edrpou_problem(value),
        FieldCheck::Rnokpp => rnokpp_problem(value),
        FieldCheck::EdrpouOrRnokpp => edrpou_or_rnokpp_problem(value),
        FieldCheck::Ipn => ipn_problem(value),
    }
}

/// Warning text for an ЄДРПОУ code, `None` when the code is valid or empty.
pub fn edrpou_warning(code: &str) -> Option<String> {
    edrpou_problem(code).map(|(_, m)| m)
}

/// Warning text for a РНОКПП, `None` when it is valid or empty.
pub fn rnokpp_warning(code: &str) -> Option<String> {
    rnokpp_problem(code).map(|(_, m)| m)
}

/// Warning for an ЄДРПОУ (8 digits) or РНОКПП (10 digits), chosen by length.
pub fn edrpou_or_rnokpp_warning(code: &str) -> Option<String> {
    edrpou_or_rnokpp_problem(code).map(|(_, m)| m)
}

/// The error text for a wrong IBAN under the shared IBAN policy
/// (`kernel::requisites::iban_problem`), as a sentence; `None` if the IBAN is valid or empty.
pub fn iban_message(iban: &str) -> Option<String> {
    let problem = requisites::iban_problem(iban)?;
    let mut chars = problem.chars();
    Some(match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => problem,
    })
}

/// Warning for the ІПН of a VAT payer ([`ipn_problem`]).
pub fn ipn_warning(ipn: &str) -> Option<String> {
    ipn_problem(ipn).map(|(_, m)| m)
}

/// Warning of a field check (see [`FieldCheck`]).
pub fn check_warning(check: FieldCheck, value: &str) -> Option<String> {
    problem(check, value).map(|(_, m)| m)
}

/// The notice of a field check (see [`FieldCheck`]), one code per question:
/// `engine.requisite_check_digit` (the check digit) and `engine.requisite_format` (the number of
/// digits). The only function for these questions: the generic check of the fields of every card
/// and document ([`register`]), `org.requisites.validate` and the setup wizard all use it.
pub fn check_notice(check: FieldCheck, value: &str) -> Option<Notice> {
    problem(check, value).map(|(p, m)| p.notice(m))
}

/// Registers the check-digit checks of Ukrainian identification codes for the fields with the
/// matching semantics (`FieldMeta::check`); the platform issues warnings through them.
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    use crate::meta::FieldSemantic;
    app.field_check(FieldSemantic::Edrpou, |v| {
        check_notice(FieldCheck::Edrpou, v)
    })
    .field_check(FieldSemantic::Rnokpp, |v| {
        check_notice(FieldCheck::Rnokpp, v)
    })
    .field_check(FieldSemantic::EdrpouOrRnokpp, |v| {
        check_notice(FieldCheck::EdrpouOrRnokpp, v)
    })
    .field_check(FieldSemantic::Ipn, |v| check_notice(FieldCheck::Ipn, v));
}

/// Parameters of `org.requisites.validate` (all optional).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RequisitesInput {
    pub edrpou: Option<String>,
    pub rnokpp: Option<String>,
    pub ipn: Option<String>,
    pub iban: Option<String>,
}

/// Warnings for the given details (`org.requisites.validate`).
pub fn check_requisites(input: &RequisitesInput) -> crate::notice::Notices {
    let mut out = crate::notice::Notices::default();
    for (field, value, check) in [
        ("edrpou", &input.edrpou, FieldCheck::Edrpou),
        ("rnokpp", &input.rnokpp, FieldCheck::Rnokpp),
        ("ipn", &input.ipn, FieldCheck::Ipn),
    ] {
        if let Some(n) = value.as_deref().and_then(|v| check_notice(check, v)) {
            out.put(n.at(field));
        }
    }
    if let Some(v) = &input.iban
        && let Some(m) = iban_message(v)
    {
        out.put(Notice::new(EngineRecordNotice::IbanInvalid, m).at("iban"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_of_platform_ux_p2() {
        assert_eq!(edrpou_warning("14360570"), None);
        assert_eq!(edrpou_warning("00032106"), None);
        assert_eq!(
            edrpou_warning("34554321").as_deref(),
            Some("Код ЄДРПОУ 34554321: контрольний розряд не збігається — перевірте код")
        );
        assert_eq!(rnokpp_warning("3000000008"), None);
        assert!(rnokpp_warning("3111111111").is_some());
        assert_eq!(iban_message("UA173000010000026007000000001"), None);
        assert_eq!(
            iban_message("UA183000010000026007000000001").as_deref(),
            Some(
                "IBAN «UA18 3000 0100 0002 6007 0000 0000 1»: контрольна сума не збігається \
                 (ISO 13616, mod 97) — перевірте цифри"
            )
        );
        assert_eq!(
            iban_message("26000000012345678901")
                .as_deref()
                .map(|m| m.starts_with("«2600")),
            Some(true)
        );
        assert_eq!(edrpou_or_rnokpp_warning("3111111116"), None);
        assert!(edrpou_or_rnokpp_warning("123").is_some());
        assert_eq!(ipn_warning("300000000011"), None);
        assert!(ipn_warning("3111111111").is_some());
        assert!(ipn_warning("12345").is_some());
        assert_eq!(edrpou_warning(""), None);
    }

    #[test]
    fn check_requisites_reports_fields() {
        let w = check_requisites(&RequisitesInput {
            edrpou: Some("34554321".into()),
            rnokpp: Some("3000000008".into()),
            ipn: None,
            iban: Some("UA183000010000026007000000001".into()),
        });
        let fields: Vec<&str> = w.iter().map(|e| e.field.as_str()).collect();
        assert_eq!(fields, vec!["edrpou", "iban"]);
    }
}
