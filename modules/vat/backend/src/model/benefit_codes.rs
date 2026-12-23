//! ДПС handbooks of tax benefits: the norm list `vat.benefit_codes` holds the VAT codes (group
//! `1406…`) of «Довідник податкових пільг, що є втратами доходів бюджету» and «Довідник інших
//! податкових пільг», one version per handbook from its «станом на» date, each code with the start
//! and end of its benefit where the handbook gives a date ([`handbook_check`]).
//!
//! **Basis.** Порядок № 1307, п. 16 пп. 7 (ред. наказу № 400): графа 9 of the tax invoice bears
//! «код відповідної пільги з податку на додану вартість згідно з Довідниками податкових пільг …,
//! які затверджені ДПС станом на дату складання податкової накладної», and a benefit not yet in
//! them gets the conditional «99999999». Порядок № 21, розд. V-1 п. 2: «У разі відсутності коду
//! пільги у довідниках податкових пільг станом на дату подання декларації» графа 3 of table 2 of Д4
//! bears «99999999». Before the first built-in handbook (31.12.2024) only the format is checked
//! (`engine::vat::is_vat_benefit_code`). A newer ДПС handbook is a new version of the list, the
//! accountant's own until a release ships it. The п. 198.5 / ст. 199 exclusions by the same codes
//! remain the core's (`engine::vat::benefits`).

use engine::norms::keys::{NormList, NormRow, NotInForce, def};
use engine::norms::{NormColumn, NormKind, NormUnit};
use engine::prelude::*;

/// VAT codes of the ДПС handbooks of tax benefits, one version per handbook from its «станом на»
/// date (Порядок № 1307, п. 16 пп. 7; Порядок № 21, розд. V-1 п. 2).
pub const BENEFIT_CODES: NormList<BenefitCodeRow, NotInForce> = NormList::new(def(
    "vat.benefit_codes",
    "Коди пільг з ПДВ за Довідниками податкових пільг ДПС",
    NormKind::List,
    None,
))
.or_not_in_force();

/// A row of the norm list `vat.benefit_codes`: a VAT code from the ДПС handbooks of tax benefits,
/// in force from the version date, with the start and end of the benefit as the handbook gives them
/// (графи 6, 7 «Початок дії пільги», «Кінець дії пільги»; an end that the handbook names by an
/// event rather than a date counts as none).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BenefitCodeRow {
    /// The code of the benefit (`1406…`).
    pub code: String,
    /// The benefit's start, per the handbook.
    #[serde(deserialize_with = "handbook_date")]
    pub from: Option<Date>,
    /// The benefit's end, per the handbook (the last day it applies).
    #[serde(deserialize_with = "handbook_date")]
    pub to: Option<Date>,
}

/// The text for a date the handbook does not give (no start stated, or an end named by an event),
/// because every column of a list is filled ([`NormRow`]).
pub const NO_HANDBOOK_DATE: &str = "немає";

/// A date of [`BenefitCodeRow`]: `РРРР-ММ-ДД`, or none for [`NO_HANDBOOK_DATE`] (also `null` or
/// blank).
fn handbook_date<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Date>, D::Error> {
    let text: Option<String> = serde::Deserialize::deserialize(d)?;
    match text.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(t) if t == NO_HANDBOOK_DATE => Ok(None),
        Some(t) => Date::parse_from_str(t, "%Y-%m-%d").map(Some).map_err(|_| {
            serde::de::Error::custom(format!("дата РРРР-ММ-ДД або «{NO_HANDBOOK_DATE}»: {t}"))
        }),
    }
}

impl NormRow for BenefitCodeRow {
    const COLUMNS: &'static [NormColumn] = &[
        NormColumn {
            name: "code",
            label: "Код пільги",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "from",
            label: "Початок дії пільги (РРРР-ММ-ДД або «немає»)",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "to",
            label: "Кінець дії пільги (РРРР-ММ-ДД або «немає»)",
            unit: NormUnit::Code,
        },
    ];
}

/// What the handbooks of the ДПС in force on a date say of a code of a VAT benefit
/// ([`handbook_check`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandbookCheck {
    /// No built-in handbook on the date (before the first one): only the format is checked.
    NoHandbook,
    /// The conditional code «99999999» of a benefit not in the handbooks.
    Conditional,
    /// The code is in the handbook and its benefit applies on the date.
    Listed,
    /// The code is not in the handbook in force on the date.
    Missing { handbook: String },
    /// The code is in the handbook, but its benefit by the handbook starts after the date or
    /// ended before it.
    NotInForce {
        handbook: String,
        from: Option<Date>,
        to: Option<Date>,
    },
}

/// The ДПС handbooks in force on `date` and what they say about `code` (Порядок № 1307, п. 16
/// пп. 7; Порядок № 21, розд. V-1 п. 2). A handbook is named by the act of the list version.
pub fn handbook_check<C: engine::BoundedReads + ?Sized>(
    ctx: &C,
    date: Date,
    code: &str,
) -> Result<HandbookCheck> {
    let code = code.trim();
    if code == engine::vat::VAT_BENEFIT_CONDITIONAL {
        return Ok(HandbookCheck::Conditional);
    }
    let Some((rows, version)) = BENEFIT_CODES.version(ctx, date)? else {
        return Ok(HandbookCheck::NoHandbook);
    };
    let handbook = version.act;
    Ok(match rows.into_iter().find(|r| r.code == code) {
        None => HandbookCheck::Missing { handbook },
        Some(r) if r.from.is_some_and(|f| f > date) || r.to.is_some_and(|t| t < date) => {
            HandbookCheck::NotInForce {
                handbook,
                from: r.from,
                to: r.to,
            }
        }
        Some(_) => HandbookCheck::Listed,
    })
}

/// The warning for a VAT benefit code that the handbooks in force on `date` do not accept
/// ([`handbook_check`]; `None` if the code is fine or there is no handbook to check it against).
/// The tax invoice and Д4 share this text.
pub fn handbook_warning<C: engine::BoundedReads + ?Sized>(
    ctx: &C,
    date: Date,
    code: &str,
) -> Result<Option<String>> {
    let on = kernel::format_date_ua(date);
    let code = code.trim();
    Ok(match handbook_check(ctx, date, code)? {
        HandbookCheck::NoHandbook | HandbookCheck::Conditional | HandbookCheck::Listed => None,
        HandbookCheck::Missing { handbook } => Some(format!(
            "коду пільги {code} немає в Довідниках податкових пільг ДПС на {on} ({handbook}): перевірте код; якщо пільги в довідниках ще немає — умовний код 99999999 з пунктом ПКУ, що передбачає звільнення (Порядок № 1307, п. 16 пп. 7)"
        )),
        HandbookCheck::NotInForce { handbook, from, to } => {
            let when = match (from, to) {
                (Some(f), _) if f > date => {
                    format!("діє з {}", kernel::format_date_ua(f))
                }
                (_, Some(t)) => format!("діє по {}", kernel::format_date_ua(t)),
                (_, None) => "не діє на цю дату".to_string(),
            };
            Some(format!(
                "пільга з кодом {code} за Довідниками податкових пільг ДПС ({handbook}) {when}, а дата — {on}: перевірте код; якщо звільнення на цю дату передбачає інша норма ПКУ, якої в довідниках ще немає, — умовний код 99999999 (Порядок № 1307, п. 16 пп. 7)"
            ))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handbook_row_reads_from_the_json_of_a_version() {
        let rows: Vec<BenefitCodeRow> = serde_json::from_str(
            r#"[{"code": "14060403", "from": "2011-01-01", "to": "немає"}, {"code": "14060204", "from": "немає", "to": null}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].code, "14060403");
        assert_eq!(rows[0].from, Date::from_ymd_opt(2011, 1, 1));
        assert_eq!(rows[1].from, None);
        assert_eq!(rows[0].to, None);
        assert!(
            serde_json::from_str::<Vec<BenefitCodeRow>>(
                r#"[{"code": "1", "from": "01.01.2011", "to": "немає"}]"#
            )
            .is_err()
        );
    }
}
