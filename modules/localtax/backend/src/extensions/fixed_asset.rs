//! Local tax objects on the core's fixed asset card (the extension `Of<FixedAsset>`): the land
//! plots and real estate kept as that asset are its related objects.

use engine::assets::FixedAsset;
use engine::extension::{ExtDecl, Extension, Of};
use engine::meta::RelatedMeta;
use engine::typed::{NoFields, NoTables};

use crate::model::catalogs::{LAND_PLOT, LandPlotData, REAL_ESTATE, RealEstateData};

/// The related objects of local taxes of a fixed asset; no fields.
pub struct LocalTaxObjectsOfAsset;

impl Extension for LocalTaxObjectsOfAsset {
    type On = Of<FixedAsset>;
    type Fields = NoFields;
    type Tables = NoTables;

    fn declare(d: &mut ExtDecl<'_, Self>) {
        d.related(RelatedMeta::catalog(
            LAND_PLOT,
            LandPlotData::F.asset.name(),
            "",
        ))
        .related(RelatedMeta::catalog(
            REAL_ESTATE,
            RealEstateData::F.asset.name(),
            "",
        ));
    }
}
