//! Report `closing.vat_declaration` {org, period} shows in the report viewer the lines of the VAT
//! return J0200126 (наказ Мінфіну від 28.01.2016 № 21 у ред. наказу від 09.08.2024 № 400; lines
//! `1.1 … 7.1, 9, 10.1 … 14, 16, 16.1, 17, 18, 19, 19.1, 20, 20.3, 21` in whole hryvnias). It is
//! also the report that the print form `closing.vat_declaration_print` prints. The VAT module
//! builds the file for the DPS through `regforms` (form J0200126).
//!
//! The closing module does not depend on the VAT module: the declaration comes from the provider of
//! the port `engine::ports::VatReturn`. Without the VAT module the report explains that the
//! declaration is not available.

pub mod print {
    pub mod vat_declaration_print;
}

use engine::kinds::Organization;
use engine::prelude::*;
use engine::report::params_object;
use engine::typed::{
    DocFields, FieldSet, Kind, Ref, ReportParams, ReportRow, ReportRowValues, TypedRow,
};
use serde::Deserialize;

use crate::domain::format::period_title;

/// A line of the VAT declaration.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VatDeclarationLine {
    /// Line code of the form (`1.1`, `9`, `10.1`, `25`).
    pub code: String,
    pub label: String,
    /// Volume of supplies / purchases without VAT.
    pub base: Amount,
    pub vat: Amount,
}

/// The VAT declaration of a month (`engine::ports::VatReturnFigures`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VatDeclaration {
    /// The reporting period in words: a month, or the quarter for a ФОП (п. 202.3 ПКУ).
    pub period_label: String,
    pub lines: Vec<VatDeclarationLine>,
    /// Total liabilities (line 9).
    pub liabilities: Amount,
    /// Total tax credit (line 17).
    pub credit: Amount,
    /// Negative value of the previous period (line 16.1).
    pub carried_in: Amount,
    /// VAT payable (line 18).
    pub payable: Amount,
    /// Negative value of the period (line 19).
    pub negative: Amount,
    /// Negative value carried to the next period (line 21).
    pub refundable: Amount,
    pub notes: Vec<String>,
}

/// Returns the section of the declaration that a line belongs to: 1 is «Податкові зобов'язання»
/// (lines 1–9), 2 is «Податковий кредит» (10–17, including 16 and 16.1), 3 is «Розрахунки з
/// бюджетом» (18–21).
pub fn section_of(code: &str) -> u8 {
    let major: u32 = code
        .split('.')
        .next()
        // saturate: a period text without its month gives month 0, which is rejected below
        .and_then(|m| m.parse().ok())
        // saturate: a period text without its month gives month 0, which is rejected below
        .unwrap_or(0);
    match major {
        0..=9 => 1,
        10..=17 => 2,
        _ => 3,
    }
}

/// Lines that are totals (printed in bold): 9, 17, 18, 19, 21.
pub const TOTAL_LINES: &[&str] = &["9", "17", "18", "19", "21"];

/// Titles of the sections of the declaration (J0200126).
pub const SECTIONS: [&str; 3] = [
    "Розділ I. Податкові зобов'язання",
    "Розділ II. Податковий кредит",
    "Розділ III. Розрахунки з бюджетом за звітний період",
];

/// The VAT declaration of `org` for `period` from the VAT module.
pub fn vat_declaration(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<VatDeclaration> {
    let Some(vat) = ctx.port::<dyn engine::ports::VatReturn>() else {
        return Err(Error::business(
            "Декларація з ПДВ недоступна: модуль обліку ПДВ не підключено",
        ));
    };
    let d = vat.declaration(ctx, org, period)?;
    Ok(VatDeclaration {
        period_label: d.period_label,
        lines: d
            .lines
            .into_iter()
            .map(|l| VatDeclarationLine {
                code: l.code,
                label: l.label,
                base: l.base,
                vat: l.vat,
            })
            .collect(),
        liabilities: d.liabilities,
        credit: d.credit,
        carried_in: d.carried_in,
        payable: d.payable,
        negative: d.negative,
        refundable: d.refundable,
        notes: d.notes.messages().map(str::to_string).collect(),
    })
}

/// The parameters of «Декларація з ПДВ»: the organization and the month.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct VatDeclarationParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "Звітний період")]
    pub period: Period,
}

/// The columns of the report: the form line, its label, the volume and the VAT.
#[derive(ReportRow, Debug, Clone, PartialEq)]
pub struct VatDeclarationRow {
    #[column(label = "Рядок")]
    pub line: String,
    #[column(label = "Показник")]
    pub label: String,
    #[column(label = "Обсяг (без ПДВ)")]
    pub base: Amount,
    #[column(label = "Сума ПДВ")]
    pub vat: Amount,
}

/// The totals of the report (not columns): the lines 9, 17, 18, 19, 21.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct VatDeclarationTotals {
    #[field(no_meta)]
    pub liabilities: Amount,
    #[field(no_meta)]
    pub credit: Amount,
    #[field(no_meta)]
    pub payable: Amount,
    #[field(no_meta)]
    pub negative: Amount,
    #[field(no_meta)]
    pub refundable: Amount,
}

/// Parameters of the report: organization and month.
pub fn vat_declaration_params(params: &Value) -> Result<(Id, Period)> {
    let row = params_object(params)?;
    let period = VatDeclarationParams::F.period;
    if row.blank_at(period) {
        return Err(Error::field(
            period.name(),
            "Вкажіть звітний період (місяць)",
        ));
    }
    let p = VatDeclarationParams::read(&row)?;
    Ok((p.org.id(), p.period))
}

/// Report `closing.vat_declaration`.
pub struct VatDeclarationReport;

impl Report for VatDeclarationReport {
    fn meta(&self) -> ReportMeta {
        // The form code depends on the payer (F0200126 for a ФОП, J0200126 for a legal entity); it
        // appears in the menu item (`crate::sections`) and in the title of the result.
        ReportMeta::of("closing.vat_declaration", "Декларація з ПДВ")
            .params(VatDeclarationParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let (org, period) = vat_declaration_params(params)?;
        let org_name = ctx.catalog_item_of(Organization::CODE, &org)?.name;
        let d = vat_declaration(ctx, &org, period)?;
        let form = if engine::tax_profile::profile_on(ctx, &org, period.last_day())?.is_fop() {
            "F0200126"
        } else {
            "J0200126"
        };
        let mut r = ReportResult::new(
            format!("Податкова декларація з податку на додану вартість ({form})"),
            format!("{org_name} · {} · грн", period_title(period).to_lowercase()),
            VatDeclarationRow::columns(),
        );
        let c = VatDeclarationRow::F;
        let mut section = 0;
        for l in &d.lines {
            let s = section_of(&l.code);
            if s != section {
                section = s;
                r.rows.push(
                    ReportRow::new(0)
                        .style(RowStyle::Group)
                        .cell(c.label.name(), SECTIONS[usize::from(s - 1)]),
                );
            }
            let total = TOTAL_LINES.contains(&l.code.as_str());
            r.rows.push(
                ReportRow::new(1)
                    .style(if total {
                        RowStyle::Total
                    } else {
                        RowStyle::Normal
                    })
                    .cell(c.line.name(), l.code.as_str())
                    .cell(c.label.name(), l.label.as_str())
                    .amount(c.base.name(), l.base)
                    .amount(c.vat.name(), l.vat),
            );
        }
        for n in &d.notes {
            r.rows
                .push(ReportRow::new(0).cell(c.label.name(), n.as_str()));
        }
        VatDeclarationTotals {
            liabilities: d.liabilities,
            credit: d.credit,
            payable: d.payable,
            negative: d.negative,
            refundable: d.refundable,
        }
        .write(&mut r.totals);
        Ok(r)
    }
}

/// Registers the report and its print form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(VatDeclarationReport)
        .print(print::vat_declaration_print::VatDeclarationPrint);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_by_line_code() {
        assert_eq!(section_of("1.1"), 1);
        assert_eq!(section_of("9"), 1);
        assert_eq!(section_of("10.1"), 2);
        assert_eq!(section_of("17"), 2);
        assert_eq!(section_of("16.1"), 2);
        assert_eq!(section_of("18"), 3);
        assert_eq!(section_of("19.1"), 3);
        assert_eq!(section_of("21"), 3);
    }
}
