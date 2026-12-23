//! `org.requisites.validate {edrpou?, rnokpp?, ipn?, iban?}` reports the problems of ЄДРПОУ,
//! РНОКПП, ІПН and IBAN before they are saved. A wrong check digit of a code is a warning. The IBAN
//! is judged by the single IBAN policy, and failing it is an error when an IBAN is saved. The IBAN
//! comes with its bank by the МФО if the program knows it: the name a bank account card takes on
//! save (so the table of the wizard shows the bank).

use schemars::JsonSchema;
use serde::Serialize;

use crate::error::Result;
use crate::requisites::{RequisitesInput, check_requisites};
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct OrgCheckRequisitesInput {
        edrpou: "string",
        rnokpp: "string",
        ipn: "string",
        iban: "string",
    }
}

/// Warnings about the check digits (`field` is `edrpou`, `rnokpp`, `ipn` or `iban`) and the bank of
/// the IBAN.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct RequisitesWarnings {
    pub warnings: crate::notice::Notices,
    /// The bank of a Ukrainian IBAN, found by its МФО (`АТ КБ «ПриватБанк»`), if the program knows
    /// it: the `bankName` that a bank account takes on save.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bank: Option<String>,
}

pub struct OrgRequisitesValidate;

impl Query for OrgRequisitesValidate {
    const NAME: &'static str = "org.requisites.validate";
    /// A pure check of the control digits: for everyone.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Перевірка кодів реквізитів";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("edrpou", "ЄДРПОУ"),
        ("rnokpp", "РНОКПП"),
        ("ipn", "ІПН"),
        ("iban", "IBAN"),
    ];
    type Speed = crate::usecase::Fast;
    type Input = OrgCheckRequisitesInput;
    type Output = RequisitesWarnings;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: OrgCheckRequisitesInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<RequisitesWarnings> {
        let bank = match input
            .iban
            .as_deref()
            .and_then(crate::accounting::cash::catalogs::iban_bank_code)
        {
            Some(mfo) => crate::accounting::catalogs::bank::bank_by_mfo(ctx, &mfo)?,
            None => None,
        };
        let requisites = RequisitesInput {
            edrpou: input.edrpou,
            rnokpp: input.rnokpp,
            ipn: input.ipn,
            iban: input.iban,
        };
        Ok(RequisitesWarnings {
            warnings: check_requisites(&requisites),
            bank,
        })
    }
}
