//! JSON-RPC methods of the financial statements (`statements.*`) as use cases: one method per file;
//! `execute` only orchestrates the domain code of [`super`].

mod approval_list;
mod approval_set_status;
mod approve;
mod category_get;
mod category_set;
mod check;
mod comparatives_get;
mod comparatives_import;
mod comparatives_set;
mod edition_list;
mod form_get;
mod manual_line_set;
mod mapping_get;
mod package_get;
mod rounding_adjustment_set;
mod share_events_get;
mod share_events_set;

pub use approval_list::{ApprovalList, RunsInput};
pub use approval_set_status::{ApprovalSetStatus, SetRunStatusInput};
pub use approve::{Approve, ApproveInput};
pub use category_get::{CategoryGet, CategoryInput};
pub use category_set::{CategorySet, SetCategoryInput};
pub use check::{Check, CheckInput};
pub use comparatives_get::{ComparativesGet, ComparativesInput};
pub use comparatives_import::{ComparativesImport, ImportComparativesInput};
pub use comparatives_set::{ComparativesSet, SetComparativesInput};
pub use edition_list::EditionList;
pub use form_get::{FormGet, FormInput};
pub use manual_line_set::{ManualLineSet, SetManualLineInput};
pub use mapping_get::MappingGet;
pub use package_get::{PackageGet, PackageInput};
pub use rounding_adjustment_set::{RoundingAdjustmentSet, SetRoundingAdjustmentInput};
pub use share_events_get::{ShareEventsGet, ShareEventsInput};
pub use share_events_set::{SetShareEventsInput, ShareEventsSet};

use engine::ModuleBuilder;
use engine::prelude::*;

/// 1004 unless `org` is an organization.
pub(crate) fn require_org(ctx: &ReadCtx<'_>, org: &Id) -> Result<()> {
    if ctx
        .catalog_item_opt(org)?
        .is_none_or(|i| i.catalog_type != "organization")
    {
        return Err(Error::not_found(
            "organization",
            org,
            "Організацію не знайдено",
        ));
    }
    Ok(())
}

/// 1004 unless `org` is an organization; 1006 for an individual entrepreneur.
pub(crate) fn require_legal_org(ctx: &ReadCtx<'_>, org: &Id) -> Result<()> {
    require_org(ctx, org)?;
    crate::queries::run::ensure_legal_entity(ctx, org)
}

engine::receipt! {
    /// What a method that sets a form's figures wrote: the organization, the form (in Latin
    /// spelling, «1-m», «2-ms», because a receipt code is Latin;
    /// [`crate::model::edition::form_code`] reads it back), the year and the month of the period (0
    /// means the column for the beginning of the year, not a period).
    pub struct FormYear {
        pub org: Id,
        pub form: engine::usecase::Code,
        pub year: i64,
        pub month: u32,
    }
}

impl FormYear {
    /// Builds the receipt for the canonical form code `form` (`1-м`, `3-н`).
    pub(crate) fn of(org: Id, form: &str, year: i32, month: u32) -> Result<FormYear> {
        let latin: String = form
            .chars()
            .map(|c| match c {
                'м' => 'm',
                'с' => 's',
                'н' => 'n',
                c => c,
            })
            .collect();
        Ok(FormYear {
            org,
            form: engine::usecase::Code::new(latin)?,
            year: i64::from(year),
            month,
        })
    }

    /// The canonical code of the form.
    pub(crate) fn form(&self) -> Result<&'static str> {
        crate::model::edition::form_code(self.form.as_str())
            .ok_or_else(|| Error::internal(format!("форма фінзвітності «{}»", self.form.as_str())))
    }

    /// The year.
    pub(crate) fn year(&self) -> Result<i32> {
        i32::try_from(self.year).map_err(|_| Error::internal(format!("рік {}", self.year)))
    }
}

/// The year of the statements methods: 2000–2100 (shared with the closing of the core).
pub(crate) fn check_year(year: i64) -> Result<i32> {
    engine::closing::usecases::check_year(year).map(kernel::Year::get)
}

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(FormGet)
        .usecase(PackageGet)
        .usecase(EditionList)
        .usecase(CategoryGet)
        .usecase(CategorySet)
        .usecase(ComparativesGet)
        .usecase(ComparativesSet)
        .usecase(ComparativesImport)
        .usecase(RoundingAdjustmentSet)
        .usecase(ManualLineSet)
        .usecase(Approve)
        .usecase(ApprovalList)
        .usecase(ApprovalSetStatus)
        .usecase(ShareEventsGet)
        .usecase(ShareEventsSet)
        .usecase(Check)
        .usecase(MappingGet);
}
