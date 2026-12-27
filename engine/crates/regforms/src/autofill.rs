//! Standard fields of a form body, filled from the organization card and the request when the
//! module's fill function did not set them and the form's XSD has them.
//!
//! | Tag | Value |
//! |---|---|
//! | `HZ` / `HZN` / `HZU` | document state (наказ № 729; п. 50.1 ПКУ) |
//! | `HZY`, `HZM` (month only) | year and month of the period |
//! | `H1KV` / `HHY` / `H3KV` / `HY` | I quarter / half-year / nine months / year |
//! | `HNAME`, `HTIN`, `HNPDV` | name, ЄДРПОУ/РНОКПП, ІПН |
//! | `HLOC`, `HZIP`, `HTEL`, `HEMAIL` | address and contacts |
//! | `HSTI` | name of the tax office from `SPR_STI` |
//! | `HKVED`, `HKVED_S`, `HKATOTTG`, `HKOATUU`, `HKOATUU_S`, `HKOPFG`, `HKOPFG_S`, `HKIL` | header codes of the financial statements and the payroll report |
//! | `HBOS`, `HKBOS`, `HBUH`, `HKBUH` | director and chief accountant: name and РНОКПП |
//! | `HFILL` | date of filling in (except in per-document forms, where it is the document date) |
//!
//! The body of a Derzhstat report (the fields «автоматичне заповнення з картки підприємства» in
//! Derzhstat's `*_тех.поля.xlsx` descriptions):
//!
//! | Tag | Value |
//! |---|---|
//! | `FIRM_EDRPOU`, `FIRM_NAME`, `FIRM_KVED`, `FIRM_ZIP` | ЄДРПОУ, name, main КВЕД and ZIP from the card |
//! | `OBL`, `RAY` | oblast and district by КАТОТТГ (as `C_REG`, `C_RAJ`) |
//! | `KATOTTG_FACT` | the 17 digits of КАТОТТГ without `UA` (приклад п. 15 формату) |
//! | `RUK` | the director's «Власне ім'я ПРІЗВИЩЕ» |
//! | `VIK_TEL`, `VIK_EMAIL` | phone and e-mail from the card |

use crate::derzhstat;
use crate::document::{DocState, FormData, Issue, IssueSource, has_body_tag};
use crate::format::XmlFormat;
use crate::forms::standard::*;
use crate::forms::{Int, Tag, Value};
use crate::package::FillRequest;
use crate::taxpayer::{Taxpayer, TaxpayerKind};
use crate::xsd::{self, Schema};
use kernel::TaxPeriodKind;

/// Whether the form's schema has the standard field `tag` in its body.
fn has<T>(schema: &Schema, tag: Tag<T>) -> bool {
    has_body_tag(schema, tag.name())
}

/// The state cannot be expressed in the form (no `HZU` in J0200126: the clarifying VAT return
/// is a separate form J0217026).
pub fn state_problem(schema: &Schema, state: DocState) -> Option<String> {
    if crate::schemas::format_of(&schema.code) == XmlFormat::Derzhstat {
        // A report to Derzhstat is corrected by sending it again: «оригіналом вважається останній
        // електронний звіт» (п. 3.8 Порядку подання електронної звітності до органів державної
        // статистики, наказ Держкомстату № 3). The format has a single state, «1 — звітний
        // документ», and numbers a correcting document in `C_DOC_TYPE` (таблиця 3 формату). It has
        // no «уточнюючий» document of п. 50.1 ПКУ.
        return (state == DocState::Clarifying).then(|| {
            format!(
                "Звіт {} до Держстату не має стану «уточнюючий»: виправлений звіт подається ще раз як «звітний новий», оригіналом вважається останній надісланий (п. 3.8 Порядку подання електронної звітності до органів державної статистики)",
                schema.code
            )
        });
    }
    let has_marks = DocState::MARKS.iter().any(|t| has(schema, *t));
    if !has_marks {
        return (state != DocState::Original).then(|| {
            format!(
                "Форма {} не має відміток стану документа: подається лише як звітна; виправлення — новим документом (для ПН — розрахунком коригування)",
                schema.code
            )
        });
    }
    if !has(schema, state.mark_tag()) {
        let hint = if schema.code.starts_with("J02") {
            " Уточнюючий розрахунок з ПДВ подається окремою формою J0217026."
        } else {
            ""
        };
        return Some(format!(
            "Форма {} не передбачає стану «{}» (відмітки {} немає в XSD).{hint}",
            schema.code,
            state.label(),
            state.mark()
        ));
    }
    None
}

/// Sets the standard field `tag` when the value is not empty, the module has not set it and the
/// form has it.
fn put<T: Value>(data: &mut FormData, schema: &Schema, tag: Tag<T>, value: T) {
    let v = value.to_value();
    if !v.is_empty() && !data.has(tag) && has(schema, tag) {
        data.set(tag.name(), v);
    }
}

/// Fills in the missing fields. `per_document` means the form is made for a source document.
pub fn apply(schema: &Schema, data: &mut FormData, req: &FillRequest, per_document: bool) {
    let t = &req.taxpayer;
    let p = req.period;
    // State mark: only when none of the three is set.
    if !DocState::MARKS.iter().any(|m| data.has(*m)) {
        put(data, schema, req.state.mark_tag(), true);
    }
    put(data, schema, HZY, Int::from(p.year_of().get()));
    if p.kind() == TaxPeriodKind::Month {
        put(data, schema, HZM, Int::from(p.end().month()));
    }
    // The quarter number of a quarterly declaration (`HZKV`, тип DGKv: J0302006, J0800108 and their
    // annexes).
    if let Some(quarter) = p.quarter_number() {
        put(data, schema, HZKV, Int::from(quarter));
    }
    let marks = [H1KV, HHY, H3KV, HY];
    if !marks.iter().any(|m| data.has(*m)) {
        let mark = match p.kind() {
            TaxPeriodKind::Quarter if p.quarter_number() == Some(1) => Some(H1KV),
            TaxPeriodKind::HalfYear => Some(HHY),
            TaxPeriodKind::NineMonths => Some(H3KV),
            TaxPeriodKind::Year => Some(HY),
            TaxPeriodKind::Month | TaxPeriodKind::Quarter => None,
        };
        if let Some(m) = mark {
            put(data, schema, m, true);
        }
    }
    put(data, schema, HNAME, t.name.clone());
    put(data, schema, HTIN, t.tin.clone());
    put(data, schema, HNPDV, Int::code(t.ipn.as_str()));
    put(data, schema, HLOC, t.address.clone());
    put(data, schema, HZIP, Int::code(t.zip.as_str()));
    put(data, schema, HTEL, t.phone.clone());
    put(data, schema, HEMAIL, t.email.clone());
    put(data, schema, HSTI, t.tax_office.name.clone());
    put(data, schema, HKVED, t.kved.clone());
    put(data, schema, HKVED_S, t.kved_name.clone());
    put(data, schema, HKATOTTG, t.katottg.clone());
    put(data, schema, HKOATUU, Int::code(t.koatuu.as_str()));
    put(data, schema, HKOATUU_S, t.territory.clone());
    put(data, schema, HKOPFG, t.kopfg.clone());
    put(data, schema, HKOPFG_S, t.legal_form.clone());
    if let Some(n) = t.employees {
        put(data, schema, HKIL, Int::from(n));
    }
    put(data, schema, HBOS, t.director_name.to_string());
    put(data, schema, HKBOS, t.director_rnokpp.clone());
    put(data, schema, HBUH, t.accountant_name.to_string());
    put(data, schema, HKBUH, t.accountant_rnokpp.clone());
    if !per_document {
        put(data, schema, HFILL, req.today);
    }
    if crate::schemas::format_of(&schema.code) == XmlFormat::Derzhstat {
        apply_stat(schema, data, t);
    }
}

/// The standard fields of the body of a Derzhstat report (see the module docs).
fn apply_stat(schema: &Schema, data: &mut FormData, t: &Taxpayer) {
    put(data, schema, FIRM_EDRPOU, t.tin.clone());
    put(data, schema, FIRM_NAME, t.name.clone());
    put(data, schema, FIRM_KVED, t.kved.clone());
    put(data, schema, FIRM_ZIP, t.zip.clone());
    if let Ok(ter) = derzhstat::territory(&t.katottg) {
        put(data, schema, OBL, ter.reg());
        put(data, schema, RAY, ter.raj());
        put(data, schema, KATOTTG_FACT, ter.digits.clone());
    }
    put(data, schema, RUK, t.director_name.to_string());
    put(data, schema, VIK_TEL, t.phone.clone());
    put(data, schema, VIK_EMAIL, t.email.clone());
}

/// What a detail of the organization card is in a form.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CardPart {
    /// A signature line of the footer: a name or a РНОКПП.
    Signature { rnokpp: bool },
    /// A code of the header (`HKOATUU`, `HKATOTTG`, `HKOPFG`, `HKVED`, `HLOC`): the field of the
    /// card is named by its label, so the accountant finds it.
    Header {
        label: &'static str,
        /// Where to get the code, shown with the error for an empty field (the same text is the
        /// hint of the card field).
        hint: Option<&'static str>,
    },
}

/// A form field filled from the organization card; its problem is reported in terms of the card
/// (`organization.koatuu`), not of the XSD tag.
struct CardRequisite {
    /// The tag in the form body.
    tag: &'static str,
    /// Field of the organization card (path of the issue: `organization.<field>`).
    field: &'static str,
    /// The value from the card.
    value: fn(&Taxpayer) -> &str,
    /// What is missing, for a legal entity and for an individual entrepreneur.
    what: [&'static str; 2],
    part: CardPart,
}

/// Which code goes into `HKOATUU` when the card has none: one text for both the engine's card
/// warning and the forms error.
pub use engine::core_catalogs::KOATUU_HINT;

/// The card details the forms take (see the module docs):
/// * the footer signatures: name and РНОКПП of the director (for an individual entrepreneur, of the
///   entrepreneur) and of the chief accountant. DPS forms require the director's signature with
///   РНОКПП (`HBOS`, `HKBOS` without `minOccurs="0"` in XSD J0200126, J0200526, J0100130, J0500111,
///   J1201016, J1201216 …; Порядок заповнення декларації з ПДВ, наказ МФУ від 28.01.2016 № 21:
///   декларацію підписують керівник і головний бухгалтер із зазначенням РНОКПП); the accountant's
///   lines are optional (`minOccurs="0"`: there is no chief accountant when the director keeps the
///   books);
/// * the header codes: `HKOATUU` is required in the XSD of the financial statements J0900108,
///   J0901107, J0901205, J0901301 (тип `DGKOATUU`, 9–10 цифр, not nillable), while a new
///   organization has only its КАТОТТГ (Кодифікатор, наказ Мінрегіону від 26.11.2020 № 290, which
///   replaced КОАТУУ); the message names the card field and which code to enter: the КОАТУУ code of
///   the same territory ([`KOATUU_HINT`]).
const CARD_REQUISITES: [CardRequisite; 9] = [
    CardRequisite {
        tag: "HBOS",
        field: "directorName",
        value: |t| t.director_name.as_str(),
        what: ["ім'я та ПРІЗВИЩЕ керівника", "ім'я та ПРІЗВИЩЕ підприємця"],
        part: CardPart::Signature { rnokpp: false },
    },
    CardRequisite {
        tag: "HKBOS",
        field: "directorRnokpp",
        value: |t| t.director_rnokpp.as_str(),
        what: ["РНОКПП керівника", "РНОКПП підприємця"],
        part: CardPart::Signature { rnokpp: true },
    },
    CardRequisite {
        tag: "HBUH",
        field: "accountantName",
        value: |t| t.accountant_name.as_str(),
        what: [
            "ім'я та ПРІЗВИЩЕ головного бухгалтера",
            "ім'я та ПРІЗВИЩЕ бухгалтера",
        ],
        part: CardPart::Signature { rnokpp: false },
    },
    CardRequisite {
        tag: "HKBUH",
        field: "accountantRnokpp",
        value: |t| t.accountant_rnokpp.as_str(),
        what: ["РНОКПП головного бухгалтера", "РНОКПП бухгалтера"],
        part: CardPart::Signature { rnokpp: true },
    },
    CardRequisite {
        tag: "HKOATUU",
        field: "koatuu",
        value: |t| t.koatuu.as_str(),
        what: ["код за КОАТУУ", "код за КОАТУУ"],
        part: CardPart::Header {
            label: "Код за КОАТУУ (застарілий)",
            hint: Some(KOATUU_HINT),
        },
    },
    CardRequisite {
        tag: "HKATOTTG",
        field: "katottg",
        value: |t| t.katottg.as_str(),
        what: ["код за КАТОТТГ", "код за КАТОТТГ"],
        part: CardPart::Header {
            label: "Код за КАТОТТГ",
            hint: None,
        },
    },
    CardRequisite {
        tag: "HKOPFG",
        field: "kopfg",
        value: |t| t.kopfg.as_str(),
        what: ["код за КОПФГ", "код за КОПФГ"],
        part: CardPart::Header {
            label: "Код за КОПФГ",
            hint: None,
        },
    },
    CardRequisite {
        tag: "HKVED",
        field: "activities",
        value: |t| t.kved.as_str(),
        what: [
            "основний вид діяльності (КВЕД)",
            "основний вид діяльності (КВЕД)",
        ],
        part: CardPart::Header {
            label: "Види діяльності (КВЕД)",
            hint: None,
        },
    },
    CardRequisite {
        tag: "HLOC",
        field: "address",
        value: |t| t.address.as_str(),
        what: ["адресу", "адресу"],
        part: CardPart::Header {
            label: "Адреса",
            hint: None,
        },
    },
];

/// The card-detail tags a fill function has set itself (before [`apply`]): their values do not come
/// from the organization card, so [`card_issues`] leaves them to the XSD validation.
pub fn preset_requisites(data: &FormData) -> Vec<&'static str> {
    CARD_REQUISITES
        .iter()
        .filter(|s| data.is_set(s.tag))
        .map(|s| s.tag)
        .collect()
}

/// Problems in the organization card that make the form invalid (signature lines and header codes),
/// stated in terms of the card (`organization.directorRnokpp`, `organization.koatuu`) instead of
/// XSD tags, and the tags whose XSD violations they replace. Runs after [`apply`]; `preset` comes
/// from [`preset_requisites`].
pub fn card_issues(
    schema: &Schema,
    preset: &[&str],
    t: &Taxpayer,
) -> (Vec<Issue>, Vec<&'static str>) {
    let mut issues = Vec::new();
    let mut covered = Vec::new();
    let Some(body) = schema.decl_at(&["DECLAR", "DECLARBODY"]) else {
        return (issues, covered);
    };
    let fop = usize::from(t.kind == TaxpayerKind::Fop);
    let code = schema.code.as_str();
    for s in &CARD_REQUISITES {
        let tag = s.tag;
        let Some(decl) = schema.child_decl(body, tag) else {
            continue;
        };
        if preset.contains(&tag) {
            continue;
        }
        let at = format!("organization.{}", s.field);
        let what = s.what[fop];
        let v = (s.value)(t);
        if v.is_empty() {
            if decl.min >= 1 {
                let message = match s.part {
                    CardPart::Signature { .. } => format!(
                        "У картці організації не заповнено {what}: це реквізит підпису, обов'язковий у формі {code} (поле {tag}), без нього файл не пройде перевірку ДПС"
                    ),
                    CardPart::Header { label, hint } => format!(
                        "У картці організації не заповнено {what} (поле «{label}»): його вимагає форма {code} (поле {tag}), без нього файл не пройде перевірку ДПС. {}Заповніть поле в картці організації (Адміністрування → Довідники → Організації) і сформуйте форму ще раз",
                        match hint {
                            Some(h) => format!("{h}. "),
                            None => String::new(),
                        }
                    ),
                };
                issues.push(Issue::error(IssueSource::Data, code, message).at(&at));
                covered.push(tag);
            } else if tag == HKBUH.name() && !t.accountant_name.is_empty() && fop == 0 {
                // HKBUH is optional in XSD, but the return is signed by the chief accountant
                // with РНОКПП (наказ МФУ № 21) when the card names one
                issues.push(
                    Issue {
                        source: IssueSource::Data,
                        ..Issue::notice(
                            code,
                            engine::notice::Notice::new(
                                crate::rules::RegformsNotice::AccountantRnokppMissing,
                                format!(
                                    "У картці організації вказано головного бухгалтера, але не заповнено {what}: форму {code} буде сформовано без нього (поле {tag})"
                                ),
                            )
                            .at(&at),
                        )
                    },
                );
            }
            continue;
        }
        if xsd::check_value(schema, &decl.ty, v).is_err() {
            let rule = match s.part {
                CardPart::Signature { rnokpp: true } => {
                    "має містити 10 цифр (для особи, яка через релігійні переконання відмовилася від РНОКПП, — серію й номер паспорта)"
                }
                CardPart::Signature { rnokpp: false } | CardPart::Header { .. } => {
                    "не відповідає вимогам форми"
                }
            };
            issues.push(
                Issue::error(
                    IssueSource::Data,
                    code,
                    format!(
                        "У картці організації {what} «{v}» {rule}: форма {code} не пройде перевірку ДПС (поле {tag})"
                    ),
                )
                .at(&at),
            );
            covered.push(tag);
        }
    }
    (issues, covered)
}
