//! `meta.sections {org?, all?}` — the client's sections with their content for an organization
//! (visibility depends on its profile); `all` shows hidden items. Saved report variants (of the
//! report builder) that have a section count as reports of that section. The menu is the caller's:
//! it contains nothing the caller may not see.
//!
//! An artifact of a database and a date (`platform::artifacts`), cached by database, the caller's
//! rights, the mark of the data classes it reads (organizations, report variants, documents,
//! permissions) and «сьогодні» (today's profile). The client asks again with `ifNoneMatch` after a
//! change or at midnight. Without a database (a call before login), it is the menu of the build: no
//! organization, no variants, every item.

use crate::error::{Error, Result};
use crate::platform::artifacts::{Artifact, ChangeClass, OfBase, Src};
use crate::platform::meta::sections::{MenuSection, PastData, sections_with};

crate::input! {
    #[derive(Debug)]
    pub struct MetaSectionsInput {
        org: "uuid",
        all: [{"default": false}, "boolean"],
    }
}

pub struct MetaSections;

impl Artifact for MetaSections {
    const NAME: &'static str = "meta.sections";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str = "Розділи інтерфейсу з вмістом для організації";
    const LABELS: &'static [(&'static str, &'static str)] = &[("all", "Показати приховане")];
    const CLASSES: &'static [ChangeClass] = &[
        ChangeClass::Organizations,
        ChangeClass::ReportVariants,
        ChangeClass::Documents,
        ChangeClass::Access,
    ];
    const TODAY: bool = true;
    type Scope = OfBase;
    type Speed = crate::usecase::Fast;
    type Input = MetaSectionsInput;
    type Output = Vec<MenuSection>;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn build(&self, input: MetaSectionsInput, src: Src<'_>) -> Result<Vec<MenuSection>> {
        let Some(ctx) = src.ctx() else {
            let app = src.app();
            return Ok(sections_with(
                app,
                None,
                input.all,
                &[],
                &PastData::default(),
                app.system_view(),
            ));
        };
        let profile = match input.org {
            Some(org) => {
                ctx.catalog_item_of("organization", &org)
                    .map_err(|_| Error::field("org", "Організацію не знайдено"))?;
                // Today's menu: the organization's profile as of today.
                ctx.profile_facts(&org, ctx.today())?.map(|p| (org, p))
            }
            None => None,
        };
        let variants = crate::platform::report::variants::placements(ctx)?;
        // Journals that no longer apply but have documents stay available for reading.
        let past = match &profile {
            Some((org, p)) => crate::platform::meta::sections::past_data(ctx, org, p.as_ref())?,
            None => PastData::default(),
        };
        Ok(sections_with(
            ctx.app(),
            profile.as_ref().map(|(_, p)| p.as_ref()),
            input.all,
            &variants,
            &past,
            ctx.access(),
        ))
    }
}
