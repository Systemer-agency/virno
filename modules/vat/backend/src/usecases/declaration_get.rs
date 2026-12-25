//! `vat.declaration.get {org, period, seaAmount?, dps?}`: a month's VAT return on the form of наказ
//! № 21 у ред. наказу № 400. It returns the lines (whole hryvnias, with the unrounded sums of the
//! leaf lines), the amount to pay or to carry forward, the annexes it needs, and a preview of the
//! DPS files (J0200126, or F0200126 for an individual, with Д1, Д2, Д3, Д4) built by `regforms`
//! (`dps`: file names, XML text, problems). `regforms.export` exports the file itself (the journal
//! of submissions). `dps: false` omits the file preview and returns only the lines and the amount
//! to pay, for a caller that asks «how much VAT is due» and does not read XML.

use engine::access::ProcAction;
use engine::core_catalogs::{OrgKind, OrganizationData};
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::{Kind, TypedRow};
use engine::usecase::Access;
use engine::usecase::ErrorCode;

use crate::vat_return::queries::declaration::{self, Declaration};

engine::input! {
    #[derive(Debug)]
    pub struct VatDeclarationInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
        seaAmount: "amount",
        dps: [{"default": true}, "boolean"],
    }
}

pub struct DeclarationGet;

const LABELS: &[(&str, &str)] = &[
    ("seaAmount", "Сума за п. 200¹.3 ПКУ (ліміт СЕА ПДВ)"),
    ("dps", "З переглядом файлів ДПС"),
];

/// The preview of the return's DPS package: `{ok, files: [{form, fileName, xml}], issues}`.
/// Problems with the organization's details (no tax office, no ЄДРПОУ) are listed rather than
/// failing the return.
fn dps_preview(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: regforms::ReportPeriod,
    sea: Option<&str>,
) -> Result<Value> {
    // The form of the kind of the payer: J0200126 for a legal entity, F0200126 for an individual —
    // by the card: the other requisites may be incomplete, they are the issues of the package.
    let fop = ctx
        .catalog_item_of(Organization::CODE, org)?
        .data
        .read(OrganizationData::F.kind)?
        == Some(OrgKind::Fop);
    let codes = if fop {
        crate::vat_return::regforms::j0200126::F
    } else {
        crate::vat_return::regforms::j0200126::J
    };
    let form = regforms::forms::FormCode::as_str(codes.form);
    if regforms::registry::find(ctx, form).is_none() {
        return Ok(Value::Null);
    }
    let mut params = serde_json::Map::new();
    if let Some(s) = sea {
        params.insert("seaAmount".into(), json!(s));
    }
    let p = regforms::service::BuildParams {
        org: *org,
        form: form.into(),
        period,
        state: regforms::DocState::Original,
        doc_id: None,
        params,
    };
    Ok(match regforms::service::build(ctx, &p) {
        Ok(b) => json!({
            "ok": b.ok,
            "files": b.assembled.files.iter().map(|f| json!({
                "form": f.form, "fileName": f.file_name, "xml": f.xml,
            })).collect::<Vec<_>>(),
            "issues": b.assembled.issues,
        }),
        Err(e) => json!({
            "ok": false,
            "files": [],
            "issues": [{"severity": "ERROR", "message": e.to_string()}],
        }),
    })
}

impl Query for DeclarationGet {
    const NAME: &'static str = "vat.declaration.get";
    /// A method of the processor «Декларація з ПДВ»: `VIEW`.
    const ACCESS: Access = Access::processor("vat.declaration.get", ProcAction::View);
    const DESCRIPTION: &'static str = "Декларація з ПДВ за наказом № 21 у ред. наказу № 400 (рядки, додатки, перегляд файлу J0200126)";
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        next: &["regforms.preview"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = LABELS;
    const HINTS: &'static [(&'static str, &'static str)] = &[(
        "dps",
        "false — стисла відповідь без перегляду файлів ДПС (XML): рядки декларації і сума до сплати",
    )];
    /// No such organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound, ErrorCode::Business];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = VatDeclarationInput;
    type Output = Declaration;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: VatDeclarationInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<Declaration> {
        let sea = input.sea_amount.map(|a| *a);
        let mut decl = declaration::build(ctx, &input.org, *input.period, sea)?;
        if !input.dps {
            return Ok(decl);
        }
        // The file of the reporting period of the return: a month, or the quarter of a ФОП
        // (п. 202.3 ПКУ).
        let preview = dps_preview(
            ctx,
            &input.org,
            decl.report_period,
            sea.map(|a| a.to_string()).as_deref(),
        )?;
        if !preview.is_null() {
            decl.dps = Some(preview);
        }
        Ok(decl)
    }
}
