//! `kzep` «Класифікація зовнішньоекономічних послуг (КЗЕП)»: the state classifier of foreign trade
//! services as **dated reference data**, like `kved`. Its 271 items (12 sections, 63 subsections,
//! 172 classes, 24 reference articles) come with the `engine.kzep` set of the reference data pack;
//! they are not typed in. The program computes the structure: when the set is applied, it derives
//! the level, parent, lowest-level status and use in the form of every code from the whole set.
//!
//! The classifier: наказ Держстату від 27.02.2013 № 69 «Про затвердження Класифікації
//! зовнішньоекономічних послуг» у редакції наказу від 22.02.2022 № 51 (зі змінами наказу від
//! 23.12.2022 № 356 — лише преамбула). Order № 51 gives no date from which the edition applies, so
//! the date of the order is used (**unverified**); this does not matter for reports from 2025.
//! «КЗЕП на рівні розділу (XX) відповідає EBOPS-2010» (розд. III КЗЕП).
//!
//! The form 9-ЗЕЗ shows a service at the lowest level of the classifier (Роз'яснення Держстату щодо
//! показників форми № 9-ЗЕЗ від 09.06.2025, розд. ІІ п. 3): a class, or a subsection without
//! classes. Section 04 «подорожі» goes only into sections III–IV of the form, 07.04 (FISIM) and the
//! reference articles 05.01a–05.02e are not reported, and the insurance articles 06.0xa/b are
//! paired with their subsection ([`KzepUse`]). The card of an item of the kind «Послуга» keeps the
//! code (`item.kzep`): the code is set per item, by the kind of service actually supplied.

use chrono::NaiveDate;

use crate::catalog::{CardChecks, CatalogItem, CatalogType, Phase};
use crate::error::{Error, Result};
use crate::fields::Row;
use crate::meta::{CatalogTypeMeta, FieldSemantic};
use crate::platform::reference::{CatalogRow, ReferenceSetDef, RowType, SetRow, SetTarget};
use crate::posting::PostingReads;
use crate::typed::{CatalogFields, FieldEnum, TypedRow};

/// Code of the classifier catalog.
pub const KZEP: &str = "kzep";
/// `item.kzep`: the service's КЗЕП code (a `string` field with `codeOf = kzep`).
pub const ITEM_KZEP: &str = "kzep";

/// The data of a row of the set `engine.kzep` (schema 1): the key is the code.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KzepRow {
    /// `S` (розділ), `U` (підрозділ), `C` (клас), `R` (довідкова стаття підрозділу).
    pub level: String,
    /// The edition code of the classifier (`KZEP_2022`).
    pub edition: String,
    pub edition_label: String,
}

/// The КЗЕП set: the cards of the [`KZEP`] catalog.
pub const KZEP_SET: ReferenceSetDef = ReferenceSetDef {
    code: "engine.kzep",
    label: "КЗЕП",
    schema: 1,
    target: SetTarget::Catalog {
        catalog: KZEP,
        map: kzep_cards,
    },
    rows: RowType::of::<KzepRow>(),
    check: Some(check_kzep),
};

/// The level of a classifier item (розд. III КЗЕП: «ХХ – розділ; ХХ.XX – підрозділ; XX.XXY –
/// довідкова стаття …; ХХ.ХХ.ХХ – клас»).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum KzepLevel {
    #[value(code = "SECTION", label = "Розділ")]
    Section,
    #[value(code = "SUBSECTION", label = "Підрозділ")]
    Subsection,
    #[value(code = "CLASS", label = "Клас")]
    Class,
    #[value(code = "REF_SUBSECTION", label = "Довідкова стаття")]
    RefSubsection,
}

/// Which part of the form 9-ЗЕЗ an item goes into (Роз'яснення, розд. ІІ п. 3, розд. ІІІ–IV).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum KzepUse {
    /// The sections I–II (1–2 of № 132): export and import of services except travel.
    #[value(
        code = "SERVICES",
        label = "I–II: експорт та імпорт послуг (крім подорожей)"
    )]
    Services,
    /// Section 04, travel: sections III–IV (3–4) of the form.
    #[value(code = "TRAVEL", label = "III–IV: послуги, пов'язані з подорожами")]
    Travel,
    /// 07.04 (FISIM) and the reference articles 05.01a–05.02e: not reported.
    #[value(code = "NOT_REPORTED", label = "Не подається")]
    NotReported,
    /// The reference articles 06.0xa/b: reported in pairs with the insurance subsection.
    #[value(
        code = "INSURANCE_REF",
        label = "Довідкова стаття страхування (парний рядок)"
    )]
    InsuranceRef,
}

/// The purpose of a travel (subsections 04.01–04.07): the columns of the tables 3.2.x / 4.2.x
/// of the form.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum TravelPurpose {
    #[value(
        code = "GOV_TRIP",
        label = "Відрядження, ділові переговори (органи влади)"
    )]
    GovTrip,
    #[value(
        code = "SEASONAL",
        label = "Сезонні працівники та працівники прикордонних районів"
    )]
    Seasonal,
    #[value(
        code = "BUSINESS",
        label = "Інша ділова подорож (представники підприємств)"
    )]
    Business,
    #[value(code = "EDUCATION", label = "Освіта")]
    Education,
    #[value(code = "HEALTH", label = "Оздоровлення")]
    Health,
    #[value(code = "TOURISM", label = "Туризм")]
    Tourism,
    #[value(code = "PERSONAL", label = "Інші особисті подорожі")]
    Personal,
}

/// The subsection of each purpose of a travel (04.01–04.07).
pub const TRAVEL_PURPOSES: &[(&str, TravelPurpose)] = &[
    ("04.01", TravelPurpose::GovTrip),
    ("04.02", TravelPurpose::Seasonal),
    ("04.03", TravelPurpose::Business),
    ("04.04", TravelPurpose::Education),
    ("04.05", TravelPurpose::Health),
    ("04.06", TravelPurpose::Tourism),
    ("04.07", TravelPurpose::Personal),
];

/// One item of the classifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KzepItem {
    pub code: String,
    pub name: String,
    pub level: KzepLevel,
    /// The code of the parent (`09.02` of `09.02.01`); empty for a section.
    pub parent: String,
    /// The lowest level of detail: a class or a subsection without classes.
    pub leaf: bool,
    pub form_use: KzepUse,
    /// The purpose of a travel item, none outside section 04.
    pub travel_purpose: Option<TravelPurpose>,
}

impl KzepItem {
    /// Whether the code may be assigned to a service (an item card): it must be the lowest level of
    /// a service in sections I–II, or of travel.
    pub fn selectable(&self) -> bool {
        self.leaf && matches!(self.form_use, KzepUse::Services | KzepUse::Travel)
    }
}

fn form_use(level: KzepLevel, code: &str) -> KzepUse {
    if code.starts_with("04") {
        KzepUse::Travel
    } else if code == "07.04" || (level == KzepLevel::RefSubsection && code.starts_with("05")) {
        KzepUse::NotReported
    } else if level == KzepLevel::RefSubsection {
        KzepUse::InsuranceRef
    } else {
        KzepUse::Services
    }
}

/// The level of a row of the set (`S`, `U`, `C`, `R`).
fn level_of(code: &str) -> Option<KzepLevel> {
    match code {
        "S" => Some(KzepLevel::Section),
        "U" => Some(KzepLevel::Subsection),
        "C" => Some(KzepLevel::Class),
        "R" => Some(KzepLevel::RefSubsection),
        _ => None,
    }
}

/// The parent of a code of `level`, from the code's structure (`XX`, `XX.XX`); `None` if the code
/// is shorter than its level.
fn parent_of(level: KzepLevel, code: &str) -> Option<&str> {
    match level {
        KzepLevel::Section => Some(""),
        KzepLevel::Subsection => code.get(..2),
        KzepLevel::Class | KzepLevel::RefSubsection => code.get(..5),
    }
}

/// Builds the classifier items from the set rows, in their order, computing the structure (parent,
/// lowest level, use in the form, purpose of a travel item) from the whole set.
pub fn kzep_items(rows: &[SetRow]) -> std::result::Result<Vec<KzepItem>, String> {
    let mut parsed: Vec<(KzepLevel, &str, &str, &str)> = Vec::new();
    for r in rows {
        let level = level_of(r.text("level"))
            .ok_or_else(|| format!("код {}: невідомий рівень «{}»", r.key, r.text("level")))?;
        let parent = parent_of(level, &r.key)
            .ok_or_else(|| format!("код {} коротший за свій рівень", r.key))?;
        parsed.push((level, r.key.as_str(), r.name.as_str(), parent));
    }
    Ok(parsed
        .iter()
        .map(|&(level, code, name, parent)| {
            let leaf = match level {
                KzepLevel::Class => true,
                KzepLevel::Subsection => !parsed
                    .iter()
                    .any(|(l, c, _, _)| *l == KzepLevel::Class && c.starts_with(code)),
                // A section always has subsections; a reference article is not a service of the
                // form (`form_use`), so it is never chosen as a leaf.
                KzepLevel::Section | KzepLevel::RefSubsection => false,
            };
            let travel_purpose = TRAVEL_PURPOSES
                .iter()
                .find(|(sub, _)| code.starts_with(sub))
                .map(|(_, p)| *p);
            KzepItem {
                code: code.to_string(),
                name: name.to_string(),
                level,
                parent: parent.to_string(),
                leaf,
                form_use: form_use(level, code),
                travel_purpose,
            }
        })
        .collect())
}

/// Checks the set as a whole: the parent of every code is in the set.
fn check_kzep(rows: &[SetRow]) -> Vec<String> {
    let codes: std::collections::BTreeSet<&str> = rows.iter().map(|r| r.key.as_str()).collect();
    let mut faults = Vec::new();
    for r in rows {
        let Some(level) = level_of(r.text("level")) else {
            faults.push(format!(
                "код {}: невідомий рівень «{}»",
                r.key,
                r.text("level")
            ));
            continue;
        };
        match parent_of(level, &r.key) {
            None => faults.push(format!("код {} коротший за свій рівень", r.key)),
            Some(p) if !p.is_empty() && !codes.contains(p) => {
                faults.push(format!(
                    "код {}: батьківського коду {p} немає в наборі",
                    r.key
                ));
            }
            Some(_) => {}
        }
    }
    faults
}

/// The cards of the classifier: the structure of [`kzep_items`], the edition and the dates of
/// the row.
fn kzep_cards(rows: &[SetRow]) -> std::result::Result<Vec<CatalogRow>, String> {
    let items = kzep_items(rows)?;
    Ok(items
        .iter()
        .zip(rows)
        .map(|(i, r)| {
            let f = KzepData::F;
            let mut m = Row::new();
            m.write(f.level, i.level);
            // The parent of a section is the empty text, as the set has always written it.
            m.write_explicit(f.parent_code, i.parent.clone());
            m.write_explicit(f.leaf, i.leaf);
            m.write(f.form_use, i.form_use);
            m.write_opt(f.travel_purpose, i.travel_purpose);
            m.write_explicit(f.edition, r.text("edition").to_string());
            m.write_explicit(f.edition_label, r.text("editionLabel").to_string());
            m.write_opt(f.valid_from, r.valid_from);
            m.write_opt(f.valid_to, r.valid_to);
            CatalogRow {
                code: i.code.clone(),
                name: i.name.clone(),
                data: m,
            }
        })
        .collect())
}

/// What is wrong with a service code (`item.kzep`); `None` when the code may be assigned: it is a
/// classifier code at the lowest level, of a service or of travel.
pub fn kzep_code_problem(ctx: &dyn PostingReads, code: &str) -> Result<Option<String>> {
    let Some(item) = ctx.catalog_by_code(KZEP, code)? else {
        // Without the pack's set the code is not checked: the field refers to the catalog, which is
        // then empty, so there is nothing to choose, and the signal «Довідкові дані не завантажено»
        // says why.
        if !crate::platform::reference::is_applied(ctx, KZEP_SET.code)? {
            return Ok(None);
        }
        return Ok(Some(format!(
            "Коду «{code}» немає в Класифікації зовнішньоекономічних послуг (КЗЕП). Оберіть код (F4), наприклад 09.02.01"
        )));
    };
    let f = KzepData::F;
    // saturate: a card without the flag is not at the lowest level
    let leaf = item.data.read(f.leaf)?.unwrap_or(false);
    let usable = matches!(
        item.data.read(f.form_use)?,
        Some(KzepUse::Services | KzepUse::Travel)
    );
    Ok(if !leaf && usable {
        Some(format!(
            "«{code} {}» — узагальнений рівень КЗЕП. Оберіть клас найнижчого рівня (Роз'яснення Держстату щодо форми № 9-ЗЕЗ, розд. II п. 3)",
            item.name
        ))
    } else if !usable {
        Some(format!(
            "«{code} {}» не подається у формі № 9-ЗЕЗ як послуга (довідкова стаття або FISIM 07.04). Оберіть клас послуги",
            item.name
        ))
    } else {
        None
    })
}

crate::catalog_kind!(
    /// «Класифікатор зовнішньоекономічних послуг» (КЗЕП-2022): a code of it in a card is a
    /// `Code<KzepCatalog>`.
    pub KzepCatalog = KZEP
);

crate::typed_catalog!(KzepCatalog => KzepData);

/// The card of an item of the classifier (`kzep.data`): the structure computed of the set
/// ([`kzep_items`]), the edition and the dates of the row.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct KzepData {
    #[field(label = "Рівень", summary)]
    pub level: Option<KzepLevel>,
    #[field(label = "Вищий рівень", semantic(FieldSemantic::Code))]
    pub parent_code: Option<String>,
    #[field(label = "Найнижчий рівень (подається у звіті)")]
    pub leaf: bool,
    #[field(label = "Розділи форми № 9-ЗЕЗ")]
    pub form_use: Option<KzepUse>,
    #[field(label = "Мета подорожі")]
    pub travel_purpose: Option<TravelPurpose>,
    #[field(label = "Код редакції")]
    pub edition: Option<String>,
    #[field(label = "Редакція класифікатора")]
    pub edition_label: Option<String>,
    #[field(label = "Діє з")]
    pub valid_from: Option<NaiveDate>,
    #[field(label = "Діє до")]
    pub valid_to: Option<NaiveDate>,
}

pub(super) struct KzepType;

impl CatalogType for KzepType {
    fn meta(&self) -> CatalogTypeMeta {
        // The official classifier (the set `engine.kzep` of the pack): items are not invented.
        CatalogTypeMeta::of(
            KZEP,
            "Послуга за КЗЕП",
            "Класифікація зовнішньоекономічних послуг (КЗЕП)",
        )
        .code_label("Код КЗЕП")
        .search_by(&["code", "name"])
        .presentation("{code} {name}")
        .not_creatable()
        .data_of::<KzepData>()
    }

    fn check(
        &self,
        _r: &dyn crate::posting::BoundedReads,
        item: &CatalogItem,
        phase: Phase,
        _out: &mut CardChecks,
    ) -> Result<()> {
        match phase {
            Phase::Commit => {}
            Phase::Edit | Phase::Withdraw => return Ok(()),
        }
        let ok = item.code.len() >= 2
            && item.code.split('.').all(|g| {
                let digits: String = g.chars().take(2).collect();
                digits.len() == 2 && digits.chars().all(|c| c.is_ascii_digit())
            });
        if !ok {
            return Err(Error::field(
                "code",
                format!(
                    "Код КЗЕП «{}» має формат ХХ, ХХ.ХХ або ХХ.ХХ.ХХ, наприклад 09.02.01",
                    item.code
                ),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(spec: &[(&str, &str)]) -> Vec<SetRow> {
        spec.iter()
            .map(|(level, code)| SetRow {
                valid_from: Some(kernel::date!(2022, 2, 22)),
                ..SetRow::of(
                    code,
                    &format!("послуги {code}"),
                    &KzepRow {
                        level: (*level).into(),
                        edition: "KZEP_2022".into(),
                        edition_label: "КЗЕП-2022".into(),
                    },
                )
                .unwrap()
            })
            .collect()
    }

    /// A part of КЗЕП that covers every kind of structure (codes from the classifier).
    fn sample() -> Vec<SetRow> {
        rows(&[
            ("S", "04"),
            ("U", "04.03"),
            ("C", "04.03.04"),
            ("S", "05"),
            ("U", "05.01"),
            ("R", "05.01e"),
            ("S", "06"),
            ("U", "06.07"),
            ("R", "06.07a"),
            ("S", "07"),
            ("U", "07.04"),
            ("S", "08"),
            ("U", "08.01"),
            ("S", "09"),
            ("U", "09.02"),
            ("C", "09.02.01"),
        ])
    }

    #[test]
    fn the_structure_is_computed_of_the_set() {
        let all = kzep_items(&sample()).unwrap();
        let item = |code: &str| all.iter().find(|i| i.code == code).unwrap().clone();
        let dev = item("09.02.01");
        assert!(dev.selectable());
        assert_eq!(dev.parent, "09.02");
        assert_eq!(
            item("04.03.04").travel_purpose,
            Some(TravelPurpose::Business)
        );
        // A subsection without classes is a leaf, with classes is not.
        assert!(item("08.01").leaf);
        assert!(!item("09.02").leaf);
        assert_eq!(item("07.04").form_use, KzepUse::NotReported);
        assert!(!item("07.04").selectable());
        assert_eq!(item("05.01e").form_use, KzepUse::NotReported);
        assert_eq!(item("06.07a").form_use, KzepUse::InsuranceRef);
        let cards = kzep_cards(&sample()).unwrap();
        // A card's stored text must be exactly what the set has always written: the keys in their
        // order, an empty parent for a section, and the lowest-level flag written even when false.
        let section = cards.iter().find(|c| c.code == "04").unwrap();
        assert_eq!(
            serde_json::to_string(&section.data).unwrap(),
            r#"{"level":"SECTION","parentCode":"","leaf":false,"formUse":"TRAVEL","edition":"KZEP_2022","editionLabel":"КЗЕП-2022","validFrom":"2022-02-22"}"#
        );
        let travel = cards.iter().find(|c| c.code == "04.03.04").unwrap();
        assert_eq!(
            serde_json::to_string(&travel.data).unwrap(),
            r#"{"level":"CLASS","parentCode":"04.03","leaf":true,"formUse":"TRAVEL","travelPurpose":"BUSINESS","edition":"KZEP_2022","editionLabel":"КЗЕП-2022","validFrom":"2022-02-22"}"#
        );
        let card = cards.iter().find(|c| c.code == "08.01").unwrap();
        let f = KzepData::F;
        assert_eq!(card.data.read(f.leaf).unwrap(), Some(true));
        assert_eq!(
            card.data.read(f.valid_from).unwrap(),
            Some(kernel::date!(2022, 2, 22))
        );
    }

    #[test]
    fn a_code_without_its_parent_is_a_fault_of_the_set() {
        assert!(check_kzep(&sample()).is_empty());
        let faults = check_kzep(&rows(&[("S", "09"), ("C", "09.02.01")]));
        assert!(faults[0].contains("09.02"), "{faults:?}");
        assert!(kzep_items(&rows(&[("X", "09")])).is_err());
    }
}
