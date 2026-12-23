//! `person`: the natural person, a tenant-level card that the employee records of the organizations
//! link to.

use chrono::NaiveDate;
use kernel::{Address, PersonName, Rnokpp};
use serde_json::json;

use crate::accounting::catalogs::{data_error, data_rows, digits_n, email_ok, person_name_of_full};
use crate::catalog::{CatalogItem, CatalogType};
use crate::error::{FieldError, Result};
use crate::meta::{CatalogTypeMeta, FieldCheck, TableMeta};
use crate::notice::{EngineRecordNotice, Notice};
use crate::posting::PostingReads;
use crate::typed::{
    CardDraft, CatalogFields, CatalogInvariants, DocFields, FieldEnum, FieldSet, TypedRow,
};

/// The kind of the tax social benefit (ПКУ п. 169.1): `person.pspBenefits[].kind`.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PspKind {
    #[value(code = "BASIC", label = "100 % — пп. 169.1.1")]
    Basic,
    #[value(
        code = "CHILDREN",
        label = "100 % на кожну дитину до 18 років (двоє і більше дітей) — пп. 169.1.2"
    )]
    Children,
    #[value(
        code = "SINGLE_PARENT",
        label = "150 % на кожну дитину: одинока мати (батько), вдова (вдівець), опікун — пп. «а» пп. 169.1.3"
    )]
    SingleParent,
    #[value(
        code = "DISABLED_CHILD",
        label = "150 % на дитину з інвалідністю — пп. «б» пп. 169.1.3"
    )]
    DisabledChild,
    #[value(
        code = "CHORNOBYL",
        label = "150 % — постраждалі від Чорнобильської катастрофи 1–2 категорії — пп. «в» пп. 169.1.3"
    )]
    Chornobyl,
    #[value(
        code = "STUDENT",
        label = "150 % — учень, студент, аспірант, ординатор, ад'юнкт — пп. «г» пп. 169.1.3"
    )]
    Student,
    #[value(
        code = "DISABLED_1_2",
        label = "150 % — особа з інвалідністю I або II групи — пп. «ґ» пп. 169.1.3"
    )]
    Disabled12,
    #[value(
        code = "LIFE_SCHOLARSHIP",
        label = "150 % — довічна стипендія — пп. «д» пп. 169.1.3"
    )]
    LifeScholarship,
    #[value(
        code = "COMBAT_ABROAD",
        label = "150 % — учасник бойових дій на території інших країн — пп. «е» пп. 169.1.3"
    )]
    CombatAbroad,
    #[value(
        code = "PP_200",
        label = "200 % — особи за пп. 169.1.4 (Герої України, учасники бойових дій Другої світової війни тощо)"
    )]
    Pp200,
}

/// Kinds of the tax social benefit (ПКУ п. 169.1): the values of [`PspKind`].
pub const PSP_KINDS: &[(&str, &str)] = PspKind::OPTIONS;

/// The citizenship of a person (`person.citizenship`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Citizenship {
    #[value(code = "UA", label = "Громадянин України")]
    Ukraine,
    #[value(code = "FOREIGN", label = "Іноземець або особа без громадянства")]
    Foreign,
}

/// The sex of a person (`person.sex`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sex {
    #[value(code = "MALE", label = "Чоловіча")]
    Male,
    #[value(code = "FEMALE", label = "Жіноча")]
    Female,
}

/// The group of a disability (`person.disabilities[].group`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DisabilityGroup {
    #[value(code = "1", label = "I група")]
    First,
    #[value(code = "2", label = "II група")]
    Second,
    #[value(code = "3", label = "III група")]
    Third,
}

crate::catalog_kind!(
    /// «Фізична особа».
    pub Person = super::PERSON
);
crate::typed_catalog!(Person => PersonData);

/// A natural person's card (`person.data`; its tables are [`ChildRow`], [`PspBenefitRow`] and
/// [`DisabilityRow`]).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct PersonData {
    #[field(label = "Прізвище")]
    pub last_name: String,
    #[field(label = "Власне ім'я")]
    pub first_name: String,
    #[field(label = "По батькові")]
    pub middle_name: Option<String>,
    /// No length limit: the type removes the spaces of «1234 567 890» first; a wrong length or
    /// check digit is a warning.
    #[field(label = "РНОКПП", hint = "10 цифр", check(FieldCheck::Rnokpp), summary)]
    pub rnokpp: Option<String>,
    #[field(
        label = "Відмова від РНОКПП (релігійні переконання)",
        default_value(json!(false)),
        hint = "Тоді обов'язкові серія і номер паспорта"
    )]
    pub no_rnokpp: bool,
    #[field(label = "Паспорт (серія і номер або номер ID-картки)")]
    pub passport: Option<String>,
    #[field(label = "Громадянство", default_value(json!("UA")))]
    pub citizenship: Citizenship,
    #[field(label = "Стать")]
    pub sex: Option<Sex>,
    #[field(label = "Дата народження", summary)]
    pub birth_date: Option<NaiveDate>,
    #[field(label = "Адреса")]
    pub address: Option<Address>,
    #[field(label = "Телефон")]
    pub phone: Option<String>,
    #[field(label = "Електронна пошта")]
    pub email: Option<String>,
}

impl PersonData {
    /// The full name assembled from the name parts of the card: «Прізвище Ім'я По батькові».
    pub fn name(&self) -> PersonName {
        PersonName::new(
            &self.last_name,
            &self.first_name,
            // saturate: a person without a patronymic has a blank one
            self.middle_name.as_deref().unwrap_or_default(),
        )
    }
}

/// A row of «Діти» (`person.children`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ChildRow {
    #[field(label = "Прізвище, ім'я, по батькові")]
    pub name: String,
    #[field(label = "Дата народження")]
    pub birth_date: NaiveDate,
    #[field(label = "Дитина з інвалідністю")]
    pub disabled: bool,
}

/// A row of «Податкова соціальна пільга» (`person.pspBenefits`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PspBenefitRow {
    #[field(label = "Вид пільги")]
    pub kind: PspKind,
    #[field(label = "Діє з")]
    pub from: NaiveDate,
    #[field(label = "Діє по")]
    pub to: Option<NaiveDate>,
    #[field(label = "Підстава (заява, документ)")]
    pub basis: Option<String>,
}

/// A row of «Інвалідність» (`person.disabilities`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DisabilityRow {
    #[field(label = "Група")]
    pub group: DisabilityGroup,
    #[field(label = "Встановлено з")]
    pub from: NaiveDate,
    #[field(label = "Встановлено по")]
    pub to: Option<NaiveDate>,
    #[field(label = "Документ (довідка МСЕК, ЕКОПФО)")]
    pub document: Option<String>,
}

/// The tables of a person card (stored as arrays in `data`).
pub const CHILDREN: &str = "children";
pub const PSP_BENEFITS: &str = "pspBenefits";
pub const DISABILITIES: &str = "disabilities";

/// Tables of a person card (stored as arrays in `data`).
pub fn person_tables() -> Vec<TableMeta> {
    vec![
        TableMeta::new(CHILDREN, "Діти", ChildRow::field_metas()),
        TableMeta::new(
            PSP_BENEFITS,
            "Податкова соціальна пільга",
            PspBenefitRow::field_metas(),
        ),
        TableMeta::new(DISABILITIES, "Інвалідність", DisabilityRow::field_metas()),
    ]
}

/// The rows of a card table as drafts (a malformed value is left blank).
fn draft_rows<R: FieldSet>(data: &crate::fields::Row, table: &str) -> Vec<R::Draft> {
    data_rows(data, table)
        .iter()
        // saturate(input): `draft_rows` reads the input of a form, a card or a draft before its
        // save; the generic check of the save reports a malformed field
        .map(|r| R::read_draft(r).value)
        .collect()
}

/// Reports an inconsistent row period: «по» must not be earlier than «з» (the table metadata checks
/// the formats and the required «з»).
fn period_error(
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    path: String,
    errors: &mut Vec<FieldError>,
) {
    if let (Some(f), Some(t)) = (from, to)
        && t < f
    {
        errors.push(FieldError::new(
            format!("{path}.to"),
            "Дата закінчення дії раніша за дату початку",
        ));
    }
}

/// Passport of a person without a RNOKPP: a booklet (2 Cyrillic capitals and 6 digits) or an
/// ID card (9 digits).
pub(crate) fn passport_ok(s: &str) -> bool {
    let chars: Vec<char> = s.chars().collect();
    let booklet = chars.len() == 8
        && chars[..2]
            .iter()
            .all(|c| ('А'..='Я').contains(c) || matches!(c, 'Є' | 'І' | 'Ї' | 'Ґ'))
        && chars[2..].iter().all(char::is_ascii_digit);
    booklet || digits_n(s, 9)
}

pub(crate) struct PersonCatalog;

impl CatalogType for PersonCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        let f = <PersonData as FieldSet>::F;
        let meta = CatalogTypeMeta::of(super::PERSON, "Фізична особа", "Фізичні особи")
            // `before_save` composes the name of the last, first and middle names
            .name_computed("Складається з прізвища, імені й по батькові")
            // As the orders, the personal card and the reports name it.
            .name_label(super::FULL_NAME_LABEL)
            .search_by(&["code", "name", f.rnokpp.name()])
            .data_of::<PersonData>()
            // The quick card includes the full name of П-1, П-2 and Д1 («Ковальчук Ірина» without
            // the patronymic) and the sex of Д1 (графа 06), which is taken from the РНОКПП and is
            // to be confirmed.
            .quick(&[
                f.last_name.name(),
                f.first_name.name(),
                f.middle_name.name(),
                f.rnokpp.name(),
                f.birth_date.name(),
                f.sex.name(),
            ])
            // Semantic groups of the card details (`FieldMeta::facet`, the module guide, «Групи
            // реквізитів і позначки полів»). These cover the fields of the core; the personnel
            // module adds its fields (`CatalogExtension`) to these groups or to its own.
            .facet(
                "Особисті дані",
                &[
                    f.passport.name(),
                    f.citizenship.name(),
                    f.sex.name(),
                    f.birth_date.name(),
                ],
            )
            .facet(
                "Контакти",
                &[f.address.name(), f.phone.name(), f.email.name()],
            );
        // Tables are drawn and checked row by row by the engine (formats, required fields,
        // enumerations); `validate` adds the rules metadata cannot express.
        person_tables()
            .into_iter()
            .fold(meta, |meta, table| meta.table(table))
    }

    /// Splits a «Прізвище Ім'я По батькові» typed in a picker into the name fields (only the words
    /// given).
    fn fill_from_name(&self, item: &mut CatalogItem, name: &str) {
        let f = <PersonData as FieldSet>::F;
        let typed = person_name_of_full(name);
        for (field, value) in [
            (f.last_name, typed.last),
            (f.first_name, typed.first),
            (f.middle_name, typed.middle),
        ] {
            if !value.is_empty() {
                item.data.write(field, value);
            }
        }
    }

    fn fill(&self, r: &dyn PostingReads, item: &mut CatalogItem) -> Result<()> {
        let f = <PersonData as FieldSet>::F;
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let d = item.data_draft::<PersonData>().value;
        if d.last_name.is_none() && d.first_name.is_none() && !item.name.trim().is_empty() {
            let typed = person_name_of_full(&item.name);
            item.data.write(f.last_name, typed.last);
            item.data.write(f.first_name, typed.first);
            item.data.write(f.middle_name, typed.middle);
        }
        // Removes extra spaces from the name parts and makes their full name the name of the card.
        // saturate(input): `fill` reads the input of a form, a card or a draft before its save; the
        // generic check of the save reports a malformed field
        let d = item.data_draft::<PersonData>().value;
        for (field, value) in [
            (f.last_name, &d.last_name),
            (f.first_name, &d.first_name),
            (f.middle_name, &d.middle_name),
        ] {
            if let Some(v) = value {
                let normalized = v.split_whitespace().collect::<Vec<_>>().join(" ");
                if normalized != *v {
                    item.data.write(field, normalized);
                }
            }
        }
        let full = PersonName::new(
            // saturate: a blank part of the name stays blank in the full name
            d.last_name.as_deref().unwrap_or_default(),
            // saturate: a blank part of the name stays blank in the full name
            d.first_name.as_deref().unwrap_or_default(),
            // saturate: a blank part of the name stays blank in the full name
            d.middle_name.as_deref().unwrap_or_default(),
        )
        .full();
        if !full.is_empty() {
            item.name = full;
        }
        let rnokpp = rnokpp_text(&d);
        // now: today is the upper bound for the date of birth the РНОКПП encodes (a later one is
        // not a birth date)
        let (birth, sex) = birth_and_sex(&d, r.app().today());
        if d.birth_date.is_none()
            && let Some(birth) = birth
        {
            item.data.write(f.birth_date, birth);
        }
        if d.sex.is_none()
            && let Some(sex) = sex
        {
            item.data.write(f.sex, sex);
        }
        item.data.write(f.rnokpp, rnokpp);
        let passport: String = d
            .passport
            // saturate: a person without the field prints it blank
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_uppercase();
        item.data.write(f.passport, passport);
        Ok(())
    }

    /// Warns when the birth date or the sex differs from what the РНОКПП encodes (otherwise a birth
    /// date of 28.05.1987 next to the code of 30.05.1987 goes into the notice to the ТЦК
    /// unnoticed). It is only a warning: the code itself may be the mistake, so the accountant
    /// checks the documents.
    fn check(
        &self,
        _r: &dyn crate::posting::BoundedReads,
        item: &CatalogItem,
        phase: crate::catalog::Phase,
        out: &mut crate::catalog::CardChecks,
    ) -> Result<()> {
        match phase {
            crate::catalog::Phase::Edit => {}
            crate::catalog::Phase::Commit | crate::catalog::Phase::Withdraw => return Ok(()),
        }
        let f = <PersonData as FieldSet>::F;
        // saturate(input): `check` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let d = item.data_draft::<PersonData>().value;
        let Some(code) = d.rnokpp.as_deref().and_then(rnokpp_facts) else {
            return Ok(());
        };
        if let (Some(birth), Some(by_code)) = (d.birth_date, code.birth_date)
            && birth != by_code
        {
            out.notice(Notice::on(EngineRecordNotice::PersonBirthDateMismatch, data_error(
                f.birth_date,
                format!(
                    "Дата народження {} не збігається з РНОКПП {} (за кодом — {}): перевірте дату за паспортом і код",
                    kernel::format_date_ua(birth),
                    code.rnokpp,
                    kernel::format_date_ua(by_code)
                ),
            )));
        }
        if let Some(sex) = d.sex
            && sex != code.sex
        {
            out.notice(Notice::on(EngineRecordNotice::PersonSexMismatch, data_error(
                f.sex,
                format!(
                    "Стать «{}» не збігається з 9-ю цифрою РНОКПП {} (парна — жіноча, непарна — чоловіча): перевірте стать і код",
                    sex.label(),
                    code.rnokpp
                ),
            )));
        }
        Ok(())
    }
}

/// What a РНОКПП with a valid check digit encodes ([`rnokpp_facts`]).
pub struct RnokppFacts {
    pub rnokpp: String,
    /// The birth date (the first five digits; `None` for the day 0).
    pub birth_date: Option<NaiveDate>,
    /// The sex given by the 9th digit: even means female, odd means male. This is known from the
    /// practice of the register, not from the Положення про реєстрацію фізичних осіб у ДРФО (наказ
    /// МФУ № 822, розд. XIII п. 2 does not mention it), so it is a typical value, never a fact
    /// (unverified).
    pub sex: Sex,
}

/// The РНОКПП of a card without spaces.
fn rnokpp_text(d: &<PersonData as FieldSet>::Draft) -> String {
    d.rnokpp
        .as_deref()
        // saturate: a person without the field prints it blank
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// The birth date and the sex a card has once saved (`fill`): its own, otherwise the typical values
/// its РНОКПП encodes. A code with a wrong check digit says nothing; a value that differs from the
/// code stays, with a warning from `check` (`Phase::Edit`); a birth date after `today` is not a
/// typical value. A demo that adds the data of an extension to a card before its save reads these
/// facts here (`engine::demo::DemoCard`).
pub fn birth_and_sex(
    d: &<PersonData as FieldSet>::Draft,
    today: NaiveDate,
) -> (Option<NaiveDate>, Option<Sex>) {
    let code = rnokpp_facts(&rnokpp_text(d));
    let birth = d.birth_date.or_else(|| {
        code.as_ref()
            .and_then(|c| c.birth_date)
            .filter(|b| *b <= today)
    });
    (birth, d.sex.or(code.map(|c| c.sex)))
}

/// The birth date and the sex that a РНОКПП encodes (`kernel::Rnokpp`), when the text is a РНОКПП
/// with a valid check digit (п. 70.2 ПКУ). `None` otherwise: a wrong code says nothing.
pub fn rnokpp_facts(text: &str) -> Option<RnokppFacts> {
    let code = Rnokpp::parse(text.trim()).ok()?;
    if !code.check_digit_ok() {
        return None;
    }
    Some(RnokppFacts {
        rnokpp: code.as_str().to_string(),
        birth_date: code.birth_date(),
        sex: if code.is_female() {
            Sex::Female
        } else {
            Sex::Male
        },
    })
}

/// The invariants of a person card, checked on its data read as a draft (the platform runs them
/// together with the generic checks of the card, leaving out the values those checks reject): the
/// РНОКПП or the person's refusal of it, one card per РНОКПП, the passport, the dates, the contacts
/// and the periods in the tables.
impl CatalogInvariants for Person {
    type Reading = CardDraft<Person>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let item = &card.item;
        let f = <PersonData as FieldSet>::F;
        let d = &card.data;
        // saturate: a card without a РНОКПП is checked without it (the check of the field names it)
        let rnokpp = d.rnokpp.clone().unwrap_or_default();
        // saturate: a card without a passport is checked without it (the check of the field names
        // it)
        let passport = d.passport.clone().unwrap_or_default();
        // saturate: a blank «Немає РНОКПП» on the card counts as not ticked
        if d.no_rnokpp.unwrap_or(false) {
            if !rnokpp.is_empty() {
                errors.push(data_error(
                    f.rnokpp,
                    "Позначено відмову від РНОКПП — поле РНОКПП має бути порожнім",
                ));
            }
            if passport.is_empty() {
                errors.push(data_error(
                    f.passport,
                    "Для особи, що відмовилася від РНОКПП, вкажіть серію і номер паспорта",
                ));
            }
        } else if rnokpp.is_empty() {
            errors.push(data_error(
                f.rnokpp,
                "Вкажіть РНОКПП або позначте відмову від нього",
            ));
        } else if let Err(e) = Rnokpp::parse(&rnokpp) {
            // «РНОКПП має містити 10 цифр» (п. 70.2 ПКУ): the text of the type
            errors.push(data_error(f.rnokpp, e.message()));
        } else {
            // The core reads its own table, read-only (`own_tables().core()`).
            let dup: Option<String> = rusqlite::OptionalExtension::optional(
                ctx.own_tables()
                    .core()
                    // The query uses the key of form A, with the same text as its index.
                    .prepare_cached(RNOKPP_DUPLICATE)?
                    .query_row(rusqlite::params![item.id, rnokpp], |r| {
                        r.get::<_, String>(0)
                    }),
            )?;
            if let Some(name) = dup {
                errors.push(data_error(
                    f.rnokpp,
                    format!("Фізична особа з РНОКПП {rnokpp} уже існує: «{name}»"),
                ));
            }
        }
        if !passport.is_empty() && !passport_ok(&passport) {
            errors.push(data_error(
                f.passport,
                "Паспорт: дві літери серії і 6 цифр номера (паспорт-книжечка) або 9 цифр (ID-картка)",
            ));
        }
        let today = ctx.app().today();
        let min_date = kernel::dates::FIRST_ACCEPTED;
        if let Some(b) = d.birth_date
            && (b > today || b < min_date)
        {
            errors.push(data_error(
                f.birth_date,
                "Дата народження має бути в минулому і не раніше 1900 року",
            ));
        }
        if let Some(email) = d.email.as_deref()
            && !email_ok(email.trim())
        {
            errors.push(data_error(f.email, "Некоректна адреса електронної пошти"));
        }
        let child = <ChildRow as FieldSet>::F;
        for (i, row) in draft_rows::<ChildRow>(&item.data, CHILDREN)
            .iter()
            .enumerate()
        {
            if let Some(b) = row.birth_date
                && b > today
            {
                errors.push(FieldError::new(
                    format!("data.{CHILDREN}[{i}].{}", child.birth_date.name()),
                    "Дата народження дитини не може бути в майбутньому",
                ));
            }
        }
        for (i, row) in draft_rows::<PspBenefitRow>(&item.data, PSP_BENEFITS)
            .iter()
            .enumerate()
        {
            period_error(
                row.from,
                row.to,
                format!("data.{PSP_BENEFITS}[{i}]"),
                errors,
            );
        }
        for (i, row) in draft_rows::<DisabilityRow>(&item.data, DISABILITIES)
            .iter()
            .enumerate()
        {
            period_error(
                row.from,
                row.to,
                format!("data.{DISABILITIES}[{i}]"),
                errors,
            );
        }
        Ok(())
    }
}

/// Finds another person with the same РНОКПП: the query of the key
/// [`crate::platform::storage::tables::PERSON_RNOKPP`], read through its index.
const RNOKPP_DUPLICATE: &str = crate::__const_concat!(
    "SELECT name FROM pri_core_catalog_items WHERE id <> ?1 AND ",
    crate::platform::storage::tables::PERSON_RNOKPP.condition,
    " AND ",
    crate::platform::storage::tables::PERSON_RNOKPP.expr,
    " = ?2"
);
