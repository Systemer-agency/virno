//! Taxpayer details for `DECLARHEAD` and the standard header fields of a form body, taken from the
//! organization card.

use engine::core_catalogs::{OrgKind, OrganizationData, TaxOfficeData};
use engine::typed::{FieldId, TypedRow};
use engine::{CatalogItem, ReadCtx, Row};
use kernel::Id;
use serde::Serialize;

use crate::document::{Issue, IssueSource};
use crate::format::XmlFormat;
use crate::tax_office::TaxOffice;

/// Kind of the taxpayer: legal entity (`J…` forms) or individual entrepreneur (`F…` forms).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "RegformTaxpayerKind")]
pub enum TaxpayerKind {
    Legal,
    Fop,
}

/// What the forms need to know about the organization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformTaxpayer")]
pub struct Taxpayer {
    pub org: Id,
    pub kind: TaxpayerKind,
    /// `TIN`: ЄДРПОУ (8 digits, without padding) or РНОКПП (10 digits).
    pub tin: String,
    /// Full name (`HNAME`).
    pub name: String,
    /// ІПН of a VAT payer (`HNPDV`, `HKSEL`).
    pub ipn: String,
    pub address: String,
    pub zip: String,
    pub phone: String,
    pub email: String,
    pub kved: String,
    pub kved_name: String,
    pub katottg: String,
    pub koatuu: String,
    pub territory: String,
    pub kopfg: String,
    pub legal_form: String,
    pub employees: Option<i64>,
    /// «Власне ім'я ПРІЗВИЩЕ» (`HBOS`, `RUK`): the signature name from the card (written as for the
    /// signature or as in ЄДР), otherwise derived from the full name
    /// ([`kernel::SignatoryName::of`]).
    pub director_name: kernel::SignatoryName,
    pub director_rnokpp: String,
    /// «Власне ім'я ПРІЗВИЩЕ» (`HBUH`).
    pub accountant_name: kernel::SignatoryName,
    pub accountant_rnokpp: String,
    pub tax_office: TaxOffice,
}

/// Turns an unreadable card field (a damaged value) into a data error of the form.
fn issues_of(e: engine::Error) -> Vec<Issue> {
    vec![Issue::error(IssueSource::Data, "", e.to_string()).at("organization")]
}

/// The trimmed text of a card field, read by the field identifier (blank gives `""`, an empty value
/// in the head). A damaged value is a field error, named by the label the card declares («Код
/// ЄДРПОУ / РНОКПП», not `edrpou`).
fn text<T: ?Sized>(data: &Row, field: FieldId<T, impl Sized>) -> engine::Result<String> {
    Ok(data.text_at(field)?.trim().to_string())
}

/// [`text`] of the field `first`, or of `second` if the first is blank (the card's signature name,
/// otherwise the full name).
fn text_or<T: ?Sized, U: ?Sized>(
    data: &Row,
    first: FieldId<T, impl Sized>,
    second: FieldId<U, impl Sized>,
) -> engine::Result<String> {
    match text(data, first)? {
        s if s.is_empty() => text(data, second),
        s => Ok(s),
    }
}

/// The organization's tax office (`C_REG`, `C_RAJ`, `C_STI_ORIG`, `HSTI`). The field `taxOffice`
/// holds a reference to the catalog `tax_office` (code = `C_STI` padded to 4 digits, data
/// `cReg`/`cRaj`, name = `NAME_STI`) or, in older data, the code itself; a code is looked up in the
/// database's catalog.
fn tax_office(ctx: Option<&ReadCtx<'_>>, item: &CatalogItem) -> Result<TaxOffice, String> {
    const MISSING: &str = "У картці організації не вказано податкову інспекцію, до якої подається звітність: без неї не заповнити C_REG, C_RAJ, C_STI_ORIG і HSTI";
    let raw = item
        .data
        .get("taxOffice")
        .or_else(|| item.data.get("taxOfficeCode"));
    tax_office_of(ctx, raw).map_err(|e| match e {
        Some(text) => text,
        // Without the catalog of the pack the office cannot be chosen: say so, not «не вказано».
        None if ctx.is_some_and(|c| !offices_loaded(c)) => NOT_LOADED.to_string(),
        None => MISSING.to_string(),
    })
}

/// The rejection of a DPS form when the tax office catalog is not loaded.
pub const NOT_LOADED: &str = "Довідник податкових інспекцій (ДПІ) не завантажено: без нього не заповнити C_REG, C_RAJ, C_STI_ORIG і HSTI. Завантажте довідкові дані (Адміністрування → Довідкові дані)";

/// Whether the tax office set of the reference data pack is applied to the database. A failed read
/// counts as «not loaded», so the rejection names a cause the accountant can act on.
fn offices_loaded(ctx: &ReadCtx<'_>) -> bool {
    // saturate: a failed read of the database counts as «not loaded»; the rejection still stops the
    // form
    engine::platform::reference::is_applied(ctx, "engine.tax_offices").unwrap_or(false)
}

/// The tax office that the value of a `taxOffice` field points to (a reference to the catalog
/// `tax_office` or a `C_STI` code). `Err(None)` if the value is empty (or the reference is
/// unknown), `Err(Some(text))` if it is wrong. Modules use it for the office of another card (the
/// territorial community of local taxes).
pub fn tax_office_of(
    ctx: Option<&ReadCtx<'_>>,
    raw: Option<&serde_json::Value>,
) -> Result<TaxOffice, Option<String>> {
    let s = match raw {
        Some(serde_json::Value::String(s)) => s.trim().to_string(),
        Some(serde_json::Value::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    if s.is_empty() {
        return Err(None);
    }
    // A failed read of the catalog is a database error, not a missing office.
    let office = if s.len() <= 4 && s.bytes().all(|b| b.is_ascii_digit()) {
        let code = format!("{s:0>4}");
        let found = match ctx {
            Some(c) => c
                .catalog_by_code("tax_office", &code)
                .map_err(|e| Some(e.to_string()))?,
            None => None,
        };
        match found {
            Some(o) => o,
            None if ctx.is_some_and(|c| !offices_loaded(c)) => {
                return Err(Some(NOT_LOADED.to_string()));
            }
            None => {
                return Err(Some(format!(
                    "Податкової інспекції з кодом {code} немає в довіднику «Податкові інспекції»"
                )));
            }
        }
    } else {
        let Ok(id) = Id::parse(&s) else {
            return Err(Some(format!(
                "Некоректне посилання на податкову інспекцію: «{s}»"
            )));
        };
        match ctx {
            Some(c) => c.catalog_item_opt(&id).map_err(|e| Some(e.to_string()))?,
            None => None,
        }
        .ok_or(None)?
    };
    let Ok(c_sti) = office.code.trim().parse::<u32>() else {
        return Err(Some(format!(
            "Податкова інспекція «{}» не має коду C_STI (4 цифри) у довіднику «Податкові інспекції»",
            office.name
        )));
    };
    let num = |k: &str| {
        office
            .data
            .get(k)
            .and_then(serde_json::Value::as_u64)
            // saturate: a number of the card above u32 is absent: the code is derived from C_STI below
            .and_then(|v| u32::try_from(v).ok())
    };
    Ok(TaxOffice {
        c_sti,
        // saturate: C_REG is the first two digits of C_STI when the card does not give it (наказ № 729, SPR_STI)
        c_reg: num("cReg").unwrap_or(c_sti / 100),
        // saturate: C_RAJ is the last two digits of C_STI when the card does not give it (наказ № 729, SPR_STI)
        c_raj: num("cRaj").unwrap_or(c_sti % 100),
        name: office.name.split_whitespace().collect::<Vec<_>>().join(" "),
        district: text(&office.data, TaxOfficeData::F.district_name).map_err(|e| e.to_string())?,
        region: text(&office.data, TaxOfficeData::F.region_name).map_err(|e| e.to_string())?,
    })
}

impl Taxpayer {
    /// Reads the organization `org`. Missing details without which no DPS file can be made (tax
    /// number, tax office) are all returned together as problems.
    pub fn load(ctx: &ReadCtx<'_>, org: &Id) -> engine::Result<Result<Taxpayer, Vec<Issue>>> {
        Self::load_for(ctx, org, XmlFormat::Dps)
    }

    /// Reads the organization `org` for a form of `format`: a DPS form needs the tax office, while
    /// a Derzhstat report needs the КАТОТТГ code instead (its `C_REG`, `C_RAJ`).
    pub fn load_for(
        ctx: &ReadCtx<'_>,
        org: &Id,
        format: XmlFormat,
    ) -> engine::Result<Result<Taxpayer, Vec<Issue>>> {
        let item = ctx.catalog_item_of("organization", org)?;
        Ok(Self::from_item_for(Some(ctx), &item, format))
    }

    /// Builds the details from an organization card (`ctx` resolves the tax office reference;
    /// without it only a code in `taxOffice` is understood).
    pub fn from_item(
        ctx: Option<&ReadCtx<'_>>,
        item: &CatalogItem,
    ) -> Result<Taxpayer, Vec<Issue>> {
        Self::from_item_for(ctx, item, XmlFormat::Dps)
    }

    /// As [`Taxpayer::from_item`] for a form of `format`.
    pub fn from_item_for(
        ctx: Option<&ReadCtx<'_>>,
        item: &CatalogItem,
        format: XmlFormat,
    ) -> Result<Taxpayer, Vec<Issue>> {
        let mut issues = Vec::new();
        let (d, o) = (&item.data, OrganizationData::F);
        // The kind as the card stores it (blank means a legal entity here); an unknown kind is a
        // field error.
        let kind = if d.read_code(o.kind).map_err(issues_of)? == OrgKind::Fop.code() {
            TaxpayerKind::Fop
        } else {
            TaxpayerKind::Legal
        };
        let tin = text(d, o.edrpou).map_err(issues_of)?;
        // 5–10 digits or a passport (series + number): DGLong of common_types.xsd
        let tin_ok = crate::filename::tin_field(&tin).is_ok();
        if tin.is_empty() {
            issues.push(
                Issue::error(
                    IssueSource::Data,
                    "",
                    "У картці організації не вказано код ЄДРПОУ (для ФОП — РНОКПП): без нього не заповнити TIN і ім'я файлу",
                )
                .at("organization.edrpou"),
            );
        } else if !tin_ok {
            issues.push(
                Issue::error(
                    IssueSource::Data,
                    "",
                    format!("Код «{tin}» у картці організації не є кодом ЄДРПОУ (8 цифр) чи РНОКПП (10 цифр)"),
                )
                .at("organization.edrpou"),
            );
        }
        let office = match (tax_office(ctx, item), format) {
            (Ok(o), _) => Some(o),
            (Err(m), XmlFormat::Dps) => {
                issues.push(Issue::error(IssueSource::Data, "", m).at("organization.taxOffice"));
                None
            }
            // A statistical report is not filed to a tax office: its territory is by КАТОТТГ.
            (Err(_), XmlFormat::Derzhstat) => Some(TaxOffice {
                c_sti: 0,
                c_reg: 0,
                c_raj: 0,
                name: String::new(),
                district: String::new(),
                region: String::new(),
            }),
        };
        if format == XmlFormat::Derzhstat
            && let Err(m) = crate::derzhstat::territory(&text(d, o.katottg).map_err(issues_of)?)
        {
            issues.push(Issue::error(IssueSource::Data, "", m).at("organization.katottg"));
        }
        let office = match office {
            Some(o) if issues.is_empty() => o,
            _ => return Err(issues),
        };
        let name = match text(d, o.full_name).map_err(issues_of)? {
            s if s.is_empty() => item.name.trim().to_string(),
            s => s,
        };
        // `HNAME` of an individual entrepreneur is the entrepreneur's own name («прізвище, ім'я, по
        // батькові … платника»), without the organizational form before it
        let name = if kind == TaxpayerKind::Fop {
            engine::core_catalogs::entrepreneur_person(&name)
        } else {
            name
        };
        // An individual entrepreneur signs the forms personally: if the card has no signatory, the
        // name «Власне ім'я ПРІЗВИЩЕ» comes from the name of the entrepreneur and the РНОКПП is
        // their tax number.
        let mut director_name =
            kernel::SignatoryName::of(&text_or(d, o.director_name, o.director).map_err(issues_of)?);
        let mut director_rnokpp = text(d, o.director_rnokpp).map_err(issues_of)?;
        if kind == TaxpayerKind::Fop {
            if director_name.is_empty() {
                director_name = kernel::SignatoryName::of(&name);
            }
            if director_rnokpp.is_empty()
                && tin.len() == 10
                && tin.bytes().all(|b| b.is_ascii_digit())
            {
                director_rnokpp = tin.clone();
            }
        }
        Ok(Taxpayer {
            org: item.id,
            kind,
            tin,
            name,
            ipn: text(d, o.ipn).map_err(issues_of)?,
            // An object with the parts or an old single line (the address is a composite field).
            address: engine::core_catalogs::address_text(&item.data, "address")
                .trim()
                .to_string(),
            zip: text(d, o.zip).map_err(issues_of)?,
            phone: text(d, o.phone).map_err(issues_of)?,
            email: text(d, o.email).map_err(issues_of)?,
            kved: text(d, o.kved).map_err(issues_of)?,
            kved_name: text(d, o.kved_name).map_err(issues_of)?,
            katottg: text(d, o.katottg).map_err(issues_of)?,
            koatuu: text(d, o.koatuu).map_err(issues_of)?,
            territory: text(d, o.territory).map_err(issues_of)?,
            kopfg: text(d, o.kopfg).map_err(issues_of)?,
            legal_form: text(d, o.legal_form).map_err(issues_of)?,
            employees: d.read(o.employees).map_err(issues_of)?,
            director_name,
            director_rnokpp,
            accountant_name: kernel::SignatoryName::of(
                &text_or(d, o.accountant_name, o.accountant).map_err(issues_of)?,
            ),
            accountant_rnokpp: text(d, o.accountant_rnokpp).map_err(issues_of)?,
            tax_office: office,
        })
    }
}
