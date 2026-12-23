//! Fields that the module adds to the card of the core catalog `contract` for Держстат form № 9-ЗЕЗ
//! «Звіт про експорт-імпорт послуг» (`reports::stat_9zez`): the main mode of supply of the services
//! (гр. 2–3 of the edition № 203, from the report for the I quarter of 2027) and the permit of
//! Держекспортконтроль with the resolution of КМУ it was given under (гр. Ж, К of both editions;
//! «0» without a permit: Роз'яснення Держстату щодо форми № 9-ЗЕЗ від 09.06.2025, розд. ІІ п. 6–7).
//! The extension `Of<Contract>`.

use engine::extension::{Checks, Draft, Extension, Of, Phase, Read};
use engine::kinds::Contract;
use engine::prelude::*;
use engine::typed::{CatalogFields, FieldEnum, NoTables};

/// The modes of supply (бланк № 203), each with the code of the form ([`SupplyMode::form_code`]).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SupplyMode {
    #[value(
        code = "CROSS_BORDER",
        label = "1 — транскордонне постачання (дистанційно: Інтернет, пошта, телефон)"
    )]
    CrossBorder,
    #[value(
        code = "CONSUMPTION_ABROAD",
        label = "2 — споживання за кордоном (клієнт отримує послугу за межами своєї країни)"
    )]
    ConsumptionAbroad,
    #[value(
        code = "COMMERCIAL_PRESENCE",
        label = "3 — комерційна присутність (через філію, представництво в країні споживача)"
    )]
    CommercialPresence,
    #[value(
        code = "PRESENCE_OF_PERSONS",
        label = "4 — присутність фізичних осіб (працівник постачальника в країні споживача)"
    )]
    PresenceOfPersons,
}

impl SupplyMode {
    /// The code of the form (1–4).
    pub fn form_code(self) -> &'static str {
        match self {
            SupplyMode::CrossBorder => "1",
            SupplyMode::ConsumptionAbroad => "2",
            SupplyMode::CommercialPresence => "3",
            SupplyMode::PresenceOfPersons => "4",
        }
    }
}

/// The form code (1–4) of a contract's mode of supply; blank gives 1 (a damaged value is the error
/// of the field, which is read first).
pub fn supply_mode_code(mode: Option<SupplyMode>) -> &'static str {
    match mode {
        Some(mode) => mode.form_code(),
        // A blank mode is the cross-border supply (бланк № 203).
        None => SupplyMode::CrossBorder.form_code(),
    }
}

/// The «Звітність» section of a contract card for form № 9-ЗЕЗ.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
#[fields(classified)]
pub struct ContractStats {
    #[field(
        protected,
        label = "Основний спосіб постачання послуг",
        hint = "Для звіту № 9-ЗЕЗ з I кварталу 2027 року (гр. 2–3, наказ Держстату № 203). Порожньо — 1, транскордонне постачання",
        facet = "Звітність"
    )]
    pub service_supply_mode: Option<SupplyMode>,
    #[field(
        protected,
        label = "Номер дозволу Держекспортконтролю",
        hint = "Лише для послуг військового призначення та подвійного використання (гр. Ж звіту № 9-ЗЕЗ). Порожньо — «0»",
        facet = "Звітність"
    )]
    pub export_permit_number: Option<String>,
    #[field(
        protected,
        label = "Номер постанови КМУ, за якою видано дозвіл",
        hint = "Гр. К звіту № 9-ЗЕЗ: 1807, 1807 8 або 86. Заповнюється разом із номером дозволу",
        facet = "Звітність"
    )]
    pub export_permit_resolution: Option<String>,
    /// The contract is an import of goods (products, works, services, rights: «товар» of Закон
    /// № 959-XII ст. 1, to which Закон № 2473-VIII ст. 1 ч. 2 refers). An advance paid under it is
    /// under the limit term of the settlements until the delivery, that is, the customs declaration
    /// ІМ-40 of the products or the act of the services (Закон № 2473-VIII ст. 13 ч. 3; Постанова
    /// НБУ № 18 п. 14-2; Інструкція НБУ № 7 розд. III п. 9 пп. 3, 4); see
    /// `crate::queries::fx_supervision`. The field keeps the name `importGoods` in code: «goods» in
    /// the sense of the law. The program does not know whether an advance falls under an exception
    /// of Постанова НБУ № 67 п. 1 (the purchases of МОЗ, the treatment abroad of rare diseases, the
    /// tourist products, the defence purchases …), so the contract states it.
    #[field(
        closing_input,
        label = "Імпорт: аванс під граничним строком",
        hint = "Імпорт товарів, робіт чи послуг від нерезидента: аванс без поставки (МД ІМ-40, акта) контролюється граничним строком (п. 14-2 Постанови НБУ № 18). Не ставте для винятків п. 1 Постанови НБУ № 67",
        facet = "Умови"
    )]
    pub import_goods: bool,
    /// It is in the group «Строки» (it chooses the term), not in «Умови» beside `importGoods`,
    /// because a group holds at most eight fields (`metadata_lint`) and «Умови» would have nine.
    ///
    /// The УКТ ЗЕД code of the goods imported under the contract. It selects the special term of
    /// the norm `trade.fx_settlement_special_terms` (Постанова НБУ № 67 п. 1-5) for the contract's
    /// advances: at the time of the payment there are no goods yet to read the code from.
    #[field(
        closing_input,
        label = "Імпорт: код УКТ ЗЕД товару",
        hint = "Особливий строк Постанови НБУ № 67 (верстати 8455, 8457–8463 — 270 днів). Лише якщо за договором ввозять тільки товари цього коду; порожньо — загальний строк",
        facet = "Строки",
        pattern(r"^\d{4,10}$")
    )]
    pub import_uktzed: Option<String>,
}

/// Adds the fields at the end of a contract card and checks the permit when the card is saved.
impl Extension for ContractStats {
    type On = Of<Contract>;
    type Fields = Self;
    type Tables = NoTables;

    /// Гр. Ж «0» ⇔ гр. К «0» (Роз'яснення, розд. ІІ п. 7: «немає дозволу без постанови і
    /// навпаки»).
    fn check(
        _r: &dyn engine::BoundedReads,
        _on: &Read<Self>,
        ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        match phase {
            Phase::Commit => {}
            // This is an error only when the card is saved; there is nothing to warn about while it
            // is edited.
            Phase::Edit | Phase::Withdraw => return Ok(()),
        }
        let f = Self::F;
        let filled = |v: &Option<String>| v.as_deref().is_some_and(|s| !s.trim().is_empty());
        let (permit, resolution) = (
            filled(&ext.export_permit_number),
            filled(&ext.export_permit_resolution),
        );
        if permit && !resolution {
            out.error(
                f.export_permit_resolution,
                "Вкажіть номер постанови КМУ, за якою видано дозвіл Держекспортконтролю (гр. К звіту № 9-ЗЕЗ)",
            );
        }
        if !permit && resolution {
            out.error(
                f.export_permit_number,
                "Номер постанови заповнюють лише разом із номером дозволу Держекспортконтролю (гр. Ж звіту № 9-ЗЕЗ)",
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_codes_of_the_modes() {
        assert_eq!(supply_mode_code(None), "1");
        assert_eq!(supply_mode_code(Some(SupplyMode::PresenceOfPersons)), "4");
        assert_eq!(supply_mode_code(Some(SupplyMode::ConsumptionAbroad)), "2");
    }
}
