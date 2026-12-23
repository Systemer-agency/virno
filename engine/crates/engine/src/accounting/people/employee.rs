//! The base card `employee` (Працівники): an employee record of an organization, which holds who
//! the person is, the tab number, where and in which position they work, and from when to when. The
//! other modules read it for the accountable person of cash documents, the driver of a waybill, the
//! materially responsible person of a shop, the signatures on print forms, the РНОКПП of the person
//! who draws up a tax invoice, the persons in labour relations with a ФОП, and the subconto
//! «Працівники» of 372 and 66.
//!
//! mod-payroll extends the card with the payroll and personnel fields (the employment type, the
//! salary card IBAN, the salary, the tax benefits, the ESV, the schedules, the vacation
//! entitlements), their rules, the automatic tab numbers and the personnel documents of the card.

use chrono::NaiveDate;
use kernel::Rnokpp;

use super::PERSON;
use super::person::{Person, PersonData};
use super::position::Position;
use crate::accounting::catalogs::{Division, data_error, person_name_of_full};
use crate::catalog::{CatalogItem, CatalogItemInput, CatalogType, LinkedCard};
use crate::choice::CorePredicate;
use crate::error::{Error, FieldError, Result};
use crate::fields::Fields;
use crate::kinds::Employee;
use crate::meta::{CatalogTypeMeta, FieldSemantic};
use crate::posting::PostingReads;
use crate::typed::{CardDraft, CatalogFields, CatalogInvariants, FieldSet, Ref, TypedRow};

/// The base employee card (`employee.data`); the personnel records module extends it
/// (`AppBuilder::catalog_extension_after`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct EmployeeData {
    #[field(
        key,
        label = "Фізична особа",
        hint = "Картка фізичної особи: ПІБ окремо, стать, громадянство, діти, пільги ПСП, інвалідність; порожньо — програма знайде картку за РНОКПП або створить її з ПІБ і РНОКПП під час запису"
    )]
    pub person: Option<Ref<Person>>,
    #[field(
        label = "РНОКПП",
        key,
        hint = "Реєстраційний номер облікової картки платника податків, 10 цифр; порожньо — з картки фізичної особи",
        semantic(FieldSemantic::Rnokpp),
        fill_from(Self::F.person, <PersonData as FieldSet>::F.rnokpp.name())
    )]
    pub rnokpp: Option<String>,
    #[field(label = "Підрозділ", summary)]
    pub division: Option<Ref<Division>>,
    #[field(label = "Посада", summary)]
    pub position: Option<Ref<Position>>,
    #[field(label = "Дата прийняття")]
    pub hire_date: Option<NaiveDate>,
    #[field(label = "Дата звільнення")]
    pub dismissal_date: Option<NaiveDate>,
}
crate::typed_catalog!(Employee => EmployeeData);

/// Code of the employee catalog.
pub const EMPLOYEE: &str = "employee";

/// «Працює на дату» (`@employedOn ← date`): the employees working in the organization on the date.
/// The core declares this predicate over its own card, so a module can filter its employee fields
/// by it (the driver of a waybill) without depending on the personnel records; mod-payroll
/// evaluates it from the employment timeline of its HR orders ([`CorePredicate::provide`]). If that
/// module is not in the build, a condition on this predicate is not applied.
pub const EMPLOYED_ON: CorePredicate = CorePredicate {
    code: "employedOn",
    target: EMPLOYEE,
    label: "Працює на дату",
};

/// The base card `employee`.
pub struct EmployeeCatalog;

impl CatalogType for EmployeeCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        let f = <EmployeeData as FieldSet>::F;
        CatalogTypeMeta::of(EMPLOYEE, "Працівник", "Працівники")
            // An organization with employees
            .applies(crate::platform::meta::sections::Visibility::all([
                crate::platform::meta::sections::Visibility::flag(
                    crate::platform::meta::sections::ProfileFlag::HasEmployees,
                ),
                crate::platform::meta::sections::Visibility::flag(
                    crate::platform::meta::sections::ProfileFlag::SingleTax1,
                )
                .not(),
            ]))
            // What the card keeps in the standard fields, named as the orders, the personal card
            // (П-2) and the reports name it.
            .code_label("Табельний номер")
            .name_label(super::FULL_NAME_LABEL)
            // Fills in the full name of the chosen person, on the screen and on save when the name
            // is blank.
            .name_fill_from(f.person.name(), "name")
            .search_by(&["code", "name", f.rnokpp.name()])
            .org_scoped()
            .data_of::<EmployeeData>()
            // The quick card opened from an order shows «Фізична особа»; if it is left blank, the
            // save finds or creates the person (`linked_card`).
            .quick(&[f.person.name(), f.rnokpp.name()])
            .facet("Строки", &[f.hire_date.name(), f.dismissal_date.name()])
    }

    /// Fills the card: the РНОКПП without spaces (taken from the person card if empty), a tab
    /// number unique within the organization (an empty one gets the next number from the module
    /// that keeps the personnel records, otherwise from the generic numbering) and the full name
    /// with single spaces.
    fn fill(&self, r: &dyn PostingReads, item: &mut CatalogItem) -> Result<()> {
        let f = <EmployeeData as FieldSet>::F;
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let d = item.data_draft::<EmployeeData>().value;
        let mut rnokpp: String = d
            .rnokpp
            // saturate: an employee without the field prints it blank
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        if rnokpp.is_empty()
            && let Some(pid) = d.person
            && let Some(person) = r.catalog_item_opt(&pid.id())?
            && person.catalog_type == PERSON
        {
            rnokpp = person
                .data_draft::<PersonData>()
                // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
                // check on save reports a malformed field
                .value
                .rnokpp
                // saturate: an employee without the field prints it blank
                .unwrap_or_default();
        }
        item.data.write(f.rnokpp, rnokpp);
        item.code = item.code.trim().to_string();
        if !item.code.is_empty()
            // saturate(input): if the organization of the card being saved is damaged, the check of
            // its reference field reports that error; the uniqueness of the code is not checked
            // against it
            && let Ok(Some(org)) = item.data.get_id("org")
            && let Some(other) = r
                .catalog_items(EMPLOYEE, Some(&org))?
                .into_iter()
                .find(|e| e.code == item.code && e.id != item.id)
        {
            return Err(Error::field(
                "code",
                format!("Табельний номер {} уже має «{}»", item.code, other.name),
            ));
        }
        item.name = item.name.split_whitespace().collect::<Vec<_>>().join(" ");
        Ok(())
    }

    /// Every employee is a natural person. A card without «Фізична особа» is linked to the person
    /// with its РНОКПП (another record of the same person: a combined job, a contract), or else
    /// gets a new person with its full name and РНОКПП, whichever path writes it (the card, `Ins`
    /// from an order, the API, a seeder). Without a valid РНОКПП, or without the surname and the
    /// first name, nothing is created: [`CatalogInvariants`] below reports what is missing.
    fn linked_card(&self, r: &dyn PostingReads, item: &CatalogItem) -> Result<Option<LinkedCard>> {
        let f = <EmployeeData as FieldSet>::F;
        let d = item.data_draft::<EmployeeData>().strict()?;
        let (None, Some(text)) = (d.person, d.rnokpp) else {
            return Ok(None);
        };
        let rnokpp: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let Ok(code) = Rnokpp::parse(&rnokpp) else {
            return Ok(None);
        };
        if let Some(id) = person_by_rnokpp(r, code.as_str())? {
            return Ok(Some(LinkedCard::Existing {
                field: f.person.name(),
                id,
            }));
        }
        let Some(name) = person_name_of_employee(&item.name) else {
            return Ok(None);
        };
        let p = <PersonData as FieldSet>::F;
        let mut data = crate::fields::Row::new();
        data.write(p.last_name, name.last.clone());
        data.write(p.first_name, name.first.clone());
        if !name.middle.is_empty() {
            data.write(p.middle_name, name.middle.clone());
        }
        data.write(p.rnokpp, code.as_str().to_string());
        Ok(Some(LinkedCard::New {
            field: f.person.name(),
            catalog_type: PERSON,
            input: CatalogItemInput {
                name: Some(name.full()),
                data: Some(data),
                ..CatalogItemInput::default()
            },
        }))
    }
}

/// The first person card with this РНОКПП that is not marked for deletion, if any: the person card
/// has the rule «one card per РНОКПП».
fn person_by_rnokpp(r: &dyn PostingReads, rnokpp: &str) -> Result<Option<kernel::Id>> {
    let p = <PersonData as FieldSet>::F;
    for c in r.catalog_items(PERSON, None)? {
        if c.data.read(p.rnokpp)?.as_deref() == Some(rnokpp) {
            return Ok(Some(c.id));
        }
    }
    Ok(None)
}

/// The name of the person behind an employee record: the record's full name without a note in
/// brackets («Бондар Олег Іванович (сумісництво)»); `None` if there is no surname or no first name.
fn person_name_of_employee(full: &str) -> Option<kernel::PersonName> {
    let name = person_name_of_full(full.split('(').next()?);
    (!name.last.is_empty() && !name.first.is_empty()).then_some(name)
}

/// The invariants of an employee card, checked on its data read as a draft (the platform runs them
/// together with the generic checks of the card, leaving out the values those checks reject): the
/// person is identified (a РНОКПП or the person card, the same РНОКПП in both, 10 digits), and the
/// dismissal is not earlier than the hire.
impl CatalogInvariants for Employee {
    type Reading = CardDraft<Employee>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let item = &card.item;
        if item.is_group {
            return Ok(());
        }
        let f = <EmployeeData as FieldSet>::F;
        let d = &card.data;
        // saturate: a card without a РНОКПП is checked without it (the check of the field names it)
        let rnokpp = d.rnokpp.clone().unwrap_or_default();
        // An employee is a natural person, and the save links or creates the person (`linked_card`)
        // when it can. This block reports why it could not.
        if d.person.is_none() {
            if rnokpp.is_empty() {
                errors.push(data_error(
                    f.rnokpp,
                    "Заповніть РНОКПП або вкажіть фізичну особу",
                ));
            } else if rnokpp_is_valid(&rnokpp) && person_name_of_employee(&item.name).is_none() {
                errors.push(FieldError::new(
                    "name",
                    "Вкажіть прізвище й власне ім'я (і по батькові, якщо є): з них і РНОКПП програма створить картку фізичної особи",
                ));
            }
        }
        if let Some(pid) = d.person {
            match ctx.catalog_item_opt(&pid.id())? {
                Some(p) if p.catalog_type == PERSON => {
                    let own = p
                        .data_draft::<PersonData>()
                        // saturate(input): `check` reads a form, a card or a draft before it is
                        // saved; the generic check on save reports a malformed field
                        .value
                        .rnokpp
                        // saturate: an employee without the field prints it blank
                        .unwrap_or_default();
                    if !own.is_empty() && !rnokpp.is_empty() && own != rnokpp {
                        errors.push(data_error(
                            f.rnokpp,
                            format!(
                                "РНОКПП {rnokpp} не збігається з РНОКПП фізичної особи «{}» ({own})",
                                p.name
                            ),
                        ));
                    }
                }
                _ => errors.push(data_error(f.person, "Фізичну особу не знайдено")),
            }
        }
        if !rnokpp.is_empty() && !rnokpp_is_valid(&rnokpp) {
            errors.push(data_error(f.rnokpp, "РНОКПП має містити 10 цифр"));
        }
        if let (Some(hire), Some(dismissal)) = (d.hire_date, d.dismissal_date)
            && dismissal < hire
        {
            errors.push(data_error(
                f.dismissal_date,
                "Дата звільнення раніша за дату прийняття",
            ));
        }
        Ok(())
    }
}

/// Whether a РНОКПП of an employee card is well-formed: 10 digits (п. 70.2 ПКУ).
pub fn rnokpp_is_valid(rnokpp: &str) -> bool {
    Rnokpp::parse(rnokpp).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TestApp;
    use serde_json::json;

    /// The base card works without mod-payroll: the core registers it, identifies the person and
    /// keeps the tab numbers unique within the organization.
    #[test]
    fn the_base_card_without_the_payroll_module() {
        let mut t = TestApp::new();
        let meta = t.app.catalog_meta(EMPLOYEE).expect("employee");
        assert_eq!(meta.module, "engine");
        let names: Vec<&str> = meta.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "org",
                "person",
                "rnokpp",
                "division",
                "position",
                "hireDate",
                "dismissalDate"
            ]
        );
        let org = t.org("ТОВ «Люди»");
        let save = |t: &mut TestApp, code: &str, data: serde_json::Value| {
            t.call(
                "catalog.save",
                json!({"type": EMPLOYEE, "item": {"code": code, "name": "Бондар  Ольга   Іванівна", "data": data}}),
            )
        };
        let e = save(&mut t, "", json!({"org": org})).unwrap_err();
        assert!(format!("{e:?}").contains("Заповніть РНОКПП"), "{e:?}");
        let e = save(&mut t, "", json!({"org": org, "rnokpp": "12345"})).unwrap_err();
        assert!(format!("{e:?}").contains("10 цифр"), "{e:?}");
        let e = save(
            &mut t,
            "",
            json!({"org": org, "rnokpp": "3000000381", "hireDate": "2026-03-01", "dismissalDate": "2026-02-01"}),
        )
        .unwrap_err();
        assert!(format!("{e:?}").contains("data.dismissalDate"), "{e:?}");
        let ok = save(
            &mut t,
            "0007",
            json!({"org": org, "rnokpp": "30 0000 0381"}),
        )
        .expect("saved");
        assert_eq!(ok["name"], "Бондар Ольга Іванівна");
        assert_eq!(ok["data"]["rnokpp"], "3000000381");
        let e = save(
            &mut t,
            " 0007 ",
            json!({"org": org, "rnokpp": "3000000382"}),
        )
        .unwrap_err();
        assert!(
            format!("{e:?}").contains("Табельний номер 0007 уже має"),
            "{e:?}"
        );
        // A person card supplies the РНОКПП.
        let person = t.catalog(
            "person",
            "Гнатюк Петро Іванович",
            json!({"lastName": "Гнатюк", "firstName": "Петро", "rnokpp": "3000000383"}),
        );
        let id = t.employee(
            org,
            "Гнатюк Петро Іванович",
            json!({"rnokpp": "", "person": person}),
        );
        let item = t.ok("catalog.get", json!({"type": EMPLOYEE, "id": id}));
        assert_eq!(item["data"]["rnokpp"], "3000000383", "{item}");
    }

    /// The card labels its standard fields by what it keeps in them; on the screen, the full name
    /// and the РНОКПП come from the chosen person (the links of the choice). While a person is
    /// chosen, the full name is that person's: read-only on the form (`fieldStates.name`) and
    /// written on save. The scenario `hr/employee-name-from-person` covers the cleared person, the
    /// stored card and a card without a person.
    #[test]
    fn the_full_name_and_the_rnokpp_follow_the_person() {
        let mut t = TestApp::new();
        let meta = t.app.catalog_meta(EMPLOYEE).expect("employee").clone();
        assert_eq!(meta.code_label_text(), "Табельний номер");
        assert_eq!(meta.name_label_text(), "Прізвище, ім'я, по батькові");
        let org = t.org("ТОВ «Люди»");
        let a = t.catalog(
            "person",
            "Гончаренко Віталій Петрович",
            json!({"lastName": "Гончаренко", "firstName": "Віталій", "middleName": "Петрович", "rnokpp": "3000000381"}),
        );
        let b = t.catalog(
            "person",
            "Литвин Оксана Миколаївна",
            json!({"lastName": "Литвин", "firstName": "Оксана", "middleName": "Миколаївна", "rnokpp": "3000000382"}),
        );
        // Calculates the links and returns the changes by path and the resulting state of the name.
        let links = |t: &mut TestApp, values: serde_json::Value, previous: serde_json::Value| {
            let r = t.ok(
                "choice.links.calculate",
                json!({"form": "catalog:employee", "org": org, "values": values,
                       "changed": ["person"], "previous": previous}),
            );
            let mut out = serde_json::Map::new();
            for c in r["changes"].as_array().unwrap() {
                out.insert(c["path"].as_str().unwrap().to_string(), c["value"].clone());
            }
            (out, r["fieldStates"]["name"].clone())
        };
        // On a blank card, the person's name and РНОКПП are filled in immediately, and the name is
        // read-only.
        let (c, name) = links(
            &mut t,
            json!({"org": org, "person": a, "name": ""}),
            json!({}),
        );
        assert_eq!(c["name"], "Гончаренко Віталій Петрович", "{c:?}");
        assert_eq!(c["rnokpp"], "3000000381", "{c:?}");
        assert_eq!(name["readOnly"], true, "{name}");
        assert_eq!(
            name["hint"], "Заповнюється з картки «Фізична особа» і змінюється в ній",
            "{name}"
        );
        // With another person, the values still taken from the first one change to the new
        // person's.
        let (c, _) = links(
            &mut t,
            json!({"org": org, "person": b, "name": "Гончаренко Віталій Петрович", "rnokpp": "3000000381"}),
            json!({"person": a}),
        );
        assert_eq!(c["name"], "Литвин Оксана Миколаївна", "{c:?}");
        assert_eq!(c["rnokpp"], "3000000382", "{c:?}");
        // The name has one source, so a name typed before the person was chosen also follows the
        // person.
        let (c, _) = links(
            &mut t,
            json!({"org": org, "person": b, "name": "Литвин О. М.", "rnokpp": "3000000381"}),
            json!({"person": a}),
        );
        assert_eq!(c["name"], "Литвин Оксана Миколаївна", "{c:?}");
        // After the person is cleared, the name stays and can be typed again.
        let (c, name) = links(
            &mut t,
            json!({"org": org, "person": null, "name": "Литвин Оксана Миколаївна"}),
            json!({"person": b}),
        );
        assert!(!c.contains_key("name"), "{c:?}");
        assert_eq!(name["readOnly"], false, "{name}");
        // Through the API, without the screen, the save writes the person's name regardless of what
        // is sent.
        let saved = t.ok(
            "catalog.save",
            json!({"type": EMPLOYEE, "item": {"code": "", "name": "Литвин О.", "data": {"org": org, "person": b}}}),
        );
        assert_eq!(saved["name"], "Литвин Оксана Миколаївна", "{saved}");
        assert_eq!(saved["data"]["rnokpp"], "3000000382", "{saved}");
        // Without a person, the message names the field as the card does.
        let e = t
            .call(
                "catalog.save",
                json!({"type": EMPLOYEE, "item": {"code": "", "name": "", "data": {"org": org, "rnokpp": "3000000383"}}}),
            )
            .unwrap_err();
        assert!(
            format!("{e:?}").contains("Не заповнено поле «Прізвище, ім'я, по батькові»"),
            "{e:?}"
        );
    }

    #[test]
    fn the_rnokpp_has_ten_digits() {
        assert!(rnokpp_is_valid("3000000381"));
        assert!(!rnokpp_is_valid("300000038"));
        assert!(!rnokpp_is_valid("300000038X"));
        assert!(!rnokpp_is_valid(""));
    }
}
