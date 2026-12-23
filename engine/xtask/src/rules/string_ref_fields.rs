//! `string-ref-fields`: a person or a document named by a text (the materially responsible person
//! `responsible` / `mvo`, the source document `source_doc` / `source`, the recipient, the signer)
//! is a reference (`Ref<Person>`, `AnyDocRef`), not a `String`, because a text cannot be followed,
//! filtered or checked. A struct field with one of these names and the type `String`, `&str`,
//! `Option<String>` or `Option<&str>` in `engine` or `mod-*` is a violation. The kind «doc id as
//! text» and the rule `raw-document-ref` are to be added later. The materially responsible person
//! is in the gate everywhere: it is one field of the core, `engine::people::mvo`, a reference to an
//! employee record, and the forms print it through `engine::people::Signatory`. The `source` of an
//! entry and of a movement of the books is not a document but the code of the writer of the row
//! (`primary`, a calculator, a closing step): its type is `engine::MovementSource`, and the rule is
//! in the gate everywhere, the ledger included.
//!
//! **The persons of a document** are the master, the storekeeper and the quality control inspector
//! of a production report; the persons of a material requisition (who requested, allowed, issued
//! and received the materials); the persons who handed over and accepted the services; the head of
//! a shop; the person who approves an order or an act; the person who checked the military
//! registration; the driver of a consignment note; the cashier and the responsible person of a
//! division. They are found by the name of the field ([`PERSON_NAMES`], a stored field, not a
//! column of a report row) and, whatever the name, by the sign of the field: a stored field of a
//! text type (`#[field(label = "…")]` of a document, a table row or a card) whose label is a person
//! role of [`ROLES`], either alone or with a note in brackets («Майстер (здав)»), but not a detail
//! of the person («Водій: номер посвідчення»). Such a person is a reference to an employee record
//! (`engine::people::signer`) or to a person card.

use super::{Gate, Rule, Violation, structs, type_is};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "string-ref-fields",
    guarantee: "T-REF",
    about: "A struct field named as a person or a document (responsible, mvo, source_doc, \
            source, recipient, signer; not a report column: master, storekeeper, handed_by, \
            accepted_by, shop_head, checked_by, driver, cashier) or a stored field labelled with a person \
            role (Майстер, Комірник, Контролер ВТК, Затребував, Дозволив, Відпустив, Одержав, Здав, \
            Прийняв, Начальник цеху, Затвердив, Водій, Касир, Відповідальна особа, …) of a text type (String, &str, Option of them) in engine or \
            mod-* — a reference.",
    run,
    gate: Gate::Everywhere,
};

const NAMES: &[&str] = &[
    "responsible",
    "mvo",
    "source_doc",
    "source",
    "recipient",
    "signer",
];

/// Field names of the persons of a document or a card. These are stored fields; a column of a
/// report row (`#[column(…)]`) is the text that the report shows, not a stored person.
/// `approved_by` is not listed because the name means different roles (the approver of a fuel order
/// is found by its label «Затвердив», the one who allowed a material issue by «Дозволив»). Nor is
/// `issued_by` (the authority that issued the executive document of a deduction order is a text);
/// the persons of a requisition are found by their labels.
const PERSON_NAMES: &[&str] = &[
    "master",
    "storekeeper",
    "handed_by",
    "accepted_by",
    "shop_head",
    "checked_by",
    "driver",
    "driver_name",
    "cashier",
];

/// The person roles used as labels of stored fields: a field labelled with one of them, alone or
/// with a note in brackets, names a person.
const ROLES: &[&str] = &[
    "Майстер",
    "Комірник",
    "Контролер ВТК",
    "Затребував",
    "Дозволив",
    "Відпустив",
    "Одержав",
    "Здав",
    "Прийняв",
    "Прийняли",
    "Начальник цеху",
    "Затвердив",
    "Затверджую",
    "Водій",
    "Касир",
    "Відповідальна особа",
    "Хто провів перевірку",
    "Матеріально відповідальна особа",
];

/// The label of a stored field: the string of `label = "…"` inside `#[field(…)]`.
fn field_label(toks: &[crate::lexer::Token], attrs: std::ops::Range<usize>) -> Option<&str> {
    let at = &toks[attrs];
    let field = at.iter().position(|t| t.is_ident("field"))?;
    at[field..]
        .windows(3)
        .find_map(|w| match (&w[0], &w[1], &w[2].tok) {
            (l, eq, crate::lexer::Tok::Str(s)) if l.is_ident("label") && eq.is_punct('=') => {
                Some(s.as_str())
            }
            _ => None,
        })
}

/// Whether the label names a person: a role of [`ROLES`], alone or followed by a note in brackets.
fn is_person_label(label: &str) -> bool {
    ROLES.iter().any(|role| {
        label.strip_prefix(role).is_some_and(|rest| {
            let rest = rest.trim();
            rest.is_empty() || (rest.starts_with('(') && rest.ends_with(')'))
        })
    })
}

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_engine_or_module) {
        for s in structs(&u.code) {
            for f in &s.fields {
                let column = u.code[f.attrs.clone()].iter().any(|t| t.is_ident("column"));
                let person = NAMES.contains(&f.name.as_str())
                    || (!column && PERSON_NAMES.contains(&f.name.as_str()))
                    || field_label(&u.code, f.attrs.clone()).is_some_and(is_person_label);
                if person && type_is(&u.code, f.ty.clone(), &["String", "str"]) {
                    out.push(Violation::new(
                        &u.path,
                        f.line,
                        format!("{}.{}: text", s.name, f.name),
                    ));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::fake::found;

    #[test]
    fn a_person_or_a_document_as_text() {
        let src = "pub struct Count {
            pub responsible: Option<String>,
            source_doc: String,
            pub mvo: Option<Ref<Person>>,
            pub note: String,
            source: AnyDocRef,
        }";
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/a.rs", src),
            vec!["2 Count.responsible: text", "3 Count.source_doc: text"]
        );
    }

    #[test]
    fn a_person_of_a_document_as_text_by_its_name_or_its_label() {
        let src = r#"pub struct Header {
            pub master: Option<String>,
            #[field(label = "Майстер (здав)", facet = "Керівництво")]
            pub foreman: Option<String>,
            #[field(label = "Водій: номер посвідчення")]
            pub driver_license: Option<String>,
            #[field(label = "Касир", meta = engine::people::signer_of_card)]
            pub cashier: Option<Ref<Employee>>,
            #[field(hint = "Касир", label = "Затверджую")]
            pub head: String,
            #[column(label = "Водій")]
            pub driver_column: String,
            #[column(label = "Водій")]
            pub driver: String,
        }"#;
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/a.rs", src),
            vec![
                "2 Header.master: text",
                "4 Header.foreman: text",
                "10 Header.head: text"
            ]
        );
    }

    #[test]
    fn the_person_labels() {
        assert!(is_person_label("Майстер (здав)"));
        assert!(is_person_label("Начальник цеху"));
        assert!(is_person_label("Хто провів перевірку"));
        assert!(is_person_label("Контролер ВТК"));
        assert!(is_person_label("Відпустив"));
        assert!(is_person_label("Одержав"));
        assert!(!is_person_label("Водій: номер посвідчення"));
        assert!(!is_person_label("Начальник цеху, ПІБ і посада"));
        assert!(!is_person_label("Зміна"));
    }
}
