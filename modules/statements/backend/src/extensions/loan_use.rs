//! «Використання позикових коштів» on the contract card (the extension `Of<Contract>`): where the
//! cash flow statement shows the interest paid under the contract («за призначенням позики, тобто
//! орієнтуватися на підхід, викладений у Методичних рекомендаціях № 433 … При такому підході
//! окремий вибір в наказі про облікову політику не потрібний»).
//!
//! НП(С)БО 1, додаток 3 has both articles, «Сплачені відсотки» (3585, form № 3-н) and «Витрачання
//! на сплату відсотків» (3360), and does not say which to take. МР № 433 (recommendations, not a
//! norm) divide them by the use of the borrowed capital: п. 4.7.11 has «позиковим капіталом,
//! використаним в операційній діяльності» (3585), п. 4.33 has «використаним у фінансовій
//! діяльності» (3360). Form № 3 (the direct method) has no article 3585: the interest on a loan
//! used in operating activity goes to «Інші витрачання» (3190, МР № 433 п. 4.6.25 confirmed). The
//! default is the operating activity: working capital, purchases, settlements with suppliers. A
//! loan for non-current assets has no separate value (the capitalized interest is 3260, МР № 433
//! п. 4.19; the rest is operating by the definition of the standard, unverified).

use engine::core_catalogs::{CONTRACT_KIND_OTHER, CONTRACT_KIND_PURCHASE, ContractData};
use engine::extension::{Extension, Of};
use engine::kinds::Contract;
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{CatalogFields, NoTables};
use serde_json::json;

use crate::model::policy::InterestActivity;

/// The field of the card: the activity in which the borrowed money is used.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
#[fields(classified)]
pub struct ContractLoanUse {
    #[field(protected,
        label = "Використання позикових коштів",
        hint = "Сплачені відсотки у звіті про рух грошових коштів: операційна — 3585 / 3190, фінансова — 3360",
        default_value(json!(InterestActivity::Operating.code())),
        visible_when(Condition::field_in(ContractData::F.kind, &[CONTRACT_KIND_OTHER, CONTRACT_KIND_PURCHASE])),
        facet = "Облік"
    )]
    pub loan_use: Option<InterestActivity>,
}

impl ContractLoanUse {
    /// The activity of the interest paid under the contract card `card`: the operating one when
    /// the field is not set.
    pub fn of(card: &CatalogItem) -> Result<InterestActivity> {
        Ok(card
            .data_draft::<ContractLoanUse>()
            .strict()?
            .loan_use
            // saturate: a contract without the field gets the default of the field, operating
            .unwrap_or_default())
    }
}

impl Extension for ContractLoanUse {
    type On = Of<Contract>;
    type Fields = Self;
    type Tables = NoTables;
}
