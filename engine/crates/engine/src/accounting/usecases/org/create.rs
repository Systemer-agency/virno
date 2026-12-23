//! `org.create {draft, draftKey?}` atomically creates an organization from the wizard draft: the
//! organization, its policy, accounts, cash desk, warehouse, posted opening balances and the lock
//! date. The draft is cleared afterwards.

use serde_json::Value;

use kernel::{Amount, Id};

use crate::accounting::setup::{Commit, SetupBalance, SetupResult, postings, run_setup};
use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::platform::setup::{SetupCreated, SetupDerived};
use crate::ui_prefs::DEFAULT_DRAFT_KEY;
use crate::usecase::{Code, Command, Messages, Notices};

crate::input! {
    #[derive(Debug)]
    pub struct OrgSetupInput {
        draft: ["required", "object"],
        draftKey: ["trim", "string"],
    }
    objects { draft: crate::accounting::setup::OrgSetupDraft }
}

crate::receipt! {
    /// An object the setup created: `catalog` / `document` / `account`, its type and its id (an
    /// id, or the code of an account); its name is read again.
    pub struct CreatedRef {
        pub kind: Code,
        pub object_type: Code,
        pub id: Code,
    }
}

crate::receipt! {
    /// The totals of the opening balances that the setup computed.
    pub struct BalanceTotals {
        pub dr: Amount,
        pub cr: Amount,
        pub difference: Amount,
    }
}

crate::receipt! {
    /// What `org.create` wrote: the organization, the documents and the objects it created, and
    /// what the steps computed but the database does not keep. These are the warnings, the totals
    /// of the opening balances, the account the difference was closed to, and the values of the
    /// fields left blank (`derivedNotes`: the path of the field and how the value was computed;
    /// `derivedValues`: the values, in the same order).
    pub struct OrgCreated {
        pub org: Id,
        pub documents: Vec<Id>,
        pub created: Vec<CreatedRef>,
        pub warnings: Notices,
        pub balance: Option<BalanceTotals>,
        pub balance_closed_to: Option<Code>,
        pub derived_values: Vec<Amount>,
        pub derived_notes: Messages,
    }
}

pub struct OrgCreate;

impl Command for OrgCreate {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "org.create";
    /// The organization with its chart, policy and opening balances in one write.
    const HOLD: crate::usecase::Hold =
        crate::usecase::Hold::Long(crate::usecase::LongHold::ORG_SETUP);
    /// A new organization is the accounting setup (`setup`).
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::accounting::access::SETUP);
    const DESCRIPTION: &'static str =
        "Організація з політикою, рахунками, касою, складом і залишками";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("draft", "Чернетка майстра"), ("draftKey", "Ключ чернетки")];
    const AUDIT_KIND: Option<crate::audit::AuditKind> = Some(crate::audit::AuditKind::Settings);
    /// The wizard's «Підсумок» is `setup.preview` of the same draft.
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        preview: Some("setup.preview"),
        ..crate::usecase::Workflow::NONE
    };
    type Input = OrgSetupInput;
    type Output = OrgCreated;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<SetupResult>()
    }

    /// «Підсумок» of the setup: the names of the created objects and the entries of the created
    /// documents read after the commit.
    fn respond(&self, done: &OrgCreated, ctx: &dyn crate::InteractiveReads) -> Result<Value> {
        let created = done
            .created
            .iter()
            .map(|c| created_of(ctx, c))
            .collect::<Result<Vec<_>>>()?;
        let derived = done
            .derived_notes
            .iter()
            .zip(&done.derived_values)
            .map(|(n, v)| SetupDerived {
                field: n.field.clone(),
                value: *v,
                note: n.message.clone(),
            })
            .collect();
        Ok(serde_json::to_value(SetupResult {
            org: done.org,
            documents: done.documents.clone(),
            created,
            warnings: done.warnings.notices().clone(),
            balance: done.balance.as_ref().map(|b| SetupBalance {
                dr: b.dr,
                cr: b.cr,
                difference: b.difference,
            }),
            balance_closed_to: done
                .balance_closed_to
                .as_ref()
                .map(|c| c.as_str().to_string()),
            postings: postings(ctx, &done.documents)?,
            derived,
        })?)
    }

    fn execute(&self, input: OrgSetupInput, ctx: &mut WriteCtx<'_>) -> Result<OrgCreated> {
        let result = run_setup::<Commit>(ctx, &Value::Object(input.draft))?;
        let key = input
            .draft_key
            .unwrap_or_else(|| DEFAULT_DRAFT_KEY.to_string());
        ctx.set_setup_draft(&key, None)?;
        receipt_of(result)
    }
}

/// The receipt of a committed setup.
fn receipt_of(r: SetupResult) -> Result<OrgCreated> {
    let created = r
        .created
        .iter()
        .map(|c| {
            Ok(CreatedRef {
                kind: Code::new(c.kind.as_str())?,
                object_type: Code::new(c.object_type.as_str())?,
                id: Code::new(c.id.as_str())?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let (derived_values, derived_notes) = r
        .derived
        .into_iter()
        .map(|d| (d.value, crate::error::FieldError::new(d.field, d.note)))
        .unzip();
    Ok(OrgCreated {
        org: r.org,
        documents: r.documents,
        created,
        warnings: r.warnings.into(),
        balance: r.balance.map(|b| BalanceTotals {
            dr: b.dr,
            cr: b.cr,
            difference: b.difference,
        }),
        balance_closed_to: r.balance_closed_to.map(Code::new).transpose()?,
        derived_values,
        derived_notes: Messages::new(derived_notes),
    })
}

/// A created object with its current name in the database.
fn created_of(ctx: &dyn crate::InteractiveReads, c: &CreatedRef) -> Result<SetupCreated> {
    let id = || Id::parse(c.id.as_str()).map_err(|e| Error::internal(e.to_string()));
    let name = match c.kind.as_str() {
        "catalog" => ctx.catalog_item_of(c.object_type.as_str(), &id()?)?.name,
        "document" => ctx.document(&id()?)?.number,
        "account" => ctx
            .account(c.id.as_str())?
            .map(|a| a.name)
            .ok_or_else(|| Error::internal(format!("рахунку {} немає в плані", c.id.as_str())))?,
        other => {
            return Err(Error::internal(format!(
                "майстер створив об'єкт невідомого виду «{other}»"
            )));
        }
    };
    Ok(SetupCreated {
        kind: c.kind.as_str().to_string(),
        object_type: c.object_type.as_str().to_string(),
        id: c.id.as_str().to_string(),
        name,
    })
}
