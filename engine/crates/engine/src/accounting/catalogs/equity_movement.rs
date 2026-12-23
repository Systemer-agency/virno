//! `equity_movement`: the movements of equity with their lines of form № 4.

use crate::catalog::CatalogType;
use crate::error::{FieldError, Result};
use crate::meta::{CatalogTypeMeta, FieldSemantic};
use crate::posting::PostingReads;
use crate::typed::{CardDraft, CatalogFields, CatalogInvariants, FieldSet};

/// Rows of form № 4 «Звіт про власний капітал» (НП(С)БО 1, додаток 5) that a movement of
/// equity can be classified to: `(code, name, line)`.
pub const EQUITY_MOVEMENTS: &[(&str, &str, &str)] = &[
    (
        "policy_change",
        "Коригування: зміна облікової політики",
        "4005",
    ),
    ("error_correction", "Виправлення помилок", "4010"),
    (
        "opening_other",
        "Інші зміни залишку на початок року",
        "4090",
    ),
    (
        "net_profit",
        "Чистий прибуток (збиток) за звітний період",
        "4100",
    ),
    (
        "revaluation_noncurrent",
        "Дооцінка (уцінка) необоротних активів",
        "4111",
    ),
    (
        "revaluation_financial",
        "Дооцінка (уцінка) фінансових інструментів",
        "4112",
    ),
    ("fx_differences", "Накопичені курсові різниці", "4113"),
    (
        "oci_associates",
        "Частка іншого сукупного доходу асоційованих і спільних підприємств",
        "4114",
    ),
    ("other_oci", "Інший сукупний дохід", "4116"),
    ("dividends", "Виплати власникам (дивіденди)", "4200"),
    (
        "profit_to_capital",
        "Спрямування прибутку до зареєстрованого капіталу",
        "4205",
    ),
    (
        "reserve_capital",
        "Відрахування до резервного капіталу",
        "4210",
    ),
    (
        "profit_to_budget",
        "Сума чистого прибутку, належна до бюджету відповідно до законодавства",
        "4215",
    ),
    (
        "special_funds",
        "Сума чистого прибутку на створення спеціальних (цільових) фондів",
        "4220",
    ),
    (
        "material_incentives",
        "Сума чистого прибутку на матеріальне заохочення",
        "4225",
    ),
    ("contributions", "Внески до капіталу", "4240"),
    (
        "capital_debt_repaid",
        "Погашення заборгованості з капіталу",
        "4245",
    ),
    ("shares_buyback", "Викуп акцій (часток)", "4260"),
    (
        "shares_resale",
        "Перепродаж викуплених акцій (часток)",
        "4265",
    ),
    (
        "shares_cancellation",
        "Анулювання викуплених акцій (часток)",
        "4270",
    ),
    ("stake_withdrawal", "Вилучення частки в капіталі", "4275"),
    (
        "nominal_reduction",
        "Зменшення номінальної вартості акцій",
        "4280",
    ),
    ("other_changes", "Інші зміни в капіталі", "4290"),
    (
        "nci_change",
        "Придбання (продаж) неконтрольованої частки в дочірньому підприємстві",
        "4291",
    ),
];

/// The code of the catalog of the movements of equity.
pub const EQUITY_MOVEMENT: &str = "equity_movement";

crate::catalog_kind!(
    /// «Стаття руху капіталу».
    pub EquityMovement = EQUITY_MOVEMENT
);
crate::typed_catalog!(EquityMovement => EquityMovementData);

/// The card of a movement of equity (`equity_movement.data`): its line of form № 4.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct EquityMovementData {
    #[field(
        label = "Рядок форми № 4",
        hint = "Код рядка звіту про власний капітал, наприклад 4200",
        semantic(FieldSemantic::Code),
        summary
    )]
    pub f4_line: String,
}

pub(super) struct EquityMovementCatalog;

impl CatalogType for EquityMovementCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        CatalogTypeMeta::of(
            EQUITY_MOVEMENT,
            "Стаття руху капіталу",
            "Статті руху капіталу",
        )
        // A fixed list: one item per change line of form № 4 (НП(С)БО 1, `EQUITY_MOVEMENTS`).
        // `validate` rejects any other line, so a new item from a picker would have nothing to add.
        .not_creatable()
        // Form № 4 is a legal entity's (НП(С)БО 1; Закон № 996-XIV ст. 11)
        .applies(crate::platform::meta::sections::Visibility::legal_entity())
        // The codes are identifiers of the program (`policy_change`); the accountant reads the name
        // and the line of form № 4.
        .internal_codes()
        .data_of::<EquityMovementData>()
    }
}

/// Equity movement invariants, checked on its data read as a draft: the line of form № 4 is one of
/// the lines for changes in equity.
impl CatalogInvariants for EquityMovement {
    type Reading = CardDraft<EquityMovement>;

    fn check(
        card: &Self::Reading,
        _ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let f = <EquityMovementData as FieldSet>::F;
        // saturate: an item without a form № 4 line is checked as blank
        let line = card.data.f4_line.as_deref().unwrap_or_default();
        if !line.is_empty() && !EQUITY_MOVEMENTS.iter().any(|(_, _, l)| *l == line) {
            errors.push(FieldError::new(
                format!("data.{}", f.f4_line.name()),
                format!("Рядка {line} немає серед рядків змін капіталу форми № 4"),
            ));
        }
        Ok(())
    }
}
