//! Register `trade.customs_vat` «Митні декларації (ПДВ при імпорті)»: the VAT that a VAT payer paid
//! at customs, recorded by a posted `trade.customs_declaration`, one movement per VAT rate.
//! `mod-vat` reads it for line 11 of the VAT return and for the СЕА ПДВ limit (ΣМитн) instead of
//! guessing from account pairs (ПКУ п. 187.8, 201.12).

use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};
use engine::{Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome};
use engine::{RecorderData, RuleMeta};

/// A movement of the customs declaration register (VAT paid at customs), read by `mod-vat`: the
/// customs office, the declaration number and the VAT rate code; the customs value, duty, VAT base
/// and VAT in UAH. The register definition is generated from it.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "trade.customs_vat",
    label = "Митні декларації (ПДВ при імпорті)",
    turnover
)]
pub struct CustomsVatMove {
    #[dim(label = "Митниця")]
    pub customs: Ref<Counterparty>,
    #[dim(label = "Номер митної декларації", ctor = code(DimFormat::Text))]
    pub declaration: String,
    #[dim(label = "Ставка ПДВ", ctor = enumeration(engine::vat::VAT_RATES))]
    pub rate: String,
    #[resource(label = "Митна вартість")]
    pub customs_value: Amount,
    #[resource(label = "Мито")]
    pub duty: Amount,
    #[resource(label = "База оподаткування ПДВ")]
    pub base: Amount,
    #[resource(label = "ПДВ")]
    pub vat: Amount,
}

/// Register of customs declarations (VAT paid at customs), read by `mod-vat`.
pub const CUSTOMS_REGISTER: &str = CustomsVatMove::CODE;

/// The `trade.customs_vat` register ([`CustomsVatMove`]).
pub fn def() -> RegisterDef {
    CustomsVatMove::register_def()
}

/// The code of the register's rule.
pub const CUSTOMS_VAT_MATCHES_LEDGER: &str = "trade.customs_vat_matches_ledger";

/// `trade.customs_vat_matches_ledger` (document rule, template Т1 with the filter Т1.1 by the
/// subconto «Податок» = ПДВ): for a customs declaration, the VAT of its movements in
/// `trade.customs_vat` equals its entries Дт 641 (ПДВ) − Кт 641 (ПДВ). So the import VAT that line
/// 11 of the VAT return shows and the СЕА ПДВ limit counts (ΣМитн) is the tax credit the ledger
/// shows (ПКУ п. 187.8: the liabilities on an import arise on the date of the customs declaration;
/// п. 198.2, 201.12: the tax credit rests on the customs declaration that confirms the payment;
/// Закон № 996-XIV ст. 9 ч. 3 абз. 2). A non-payer books the import VAT into the cost of the batch,
/// so neither the register nor 641 moves. The other entries on 641 (the payment of VAT, other
/// taxes) do not come from documents of this type and are not compared.
pub struct CustomsVatMatchesLedger;

impl Invariant for CustomsVatMatchesLedger {
    fn code(&self) -> &str {
        CUSTOMS_VAT_MATCHES_LEDGER
    }

    fn label(&self) -> &str {
        "ПДВ митних декларацій у регістрі відповідає проводкам Дт 641 Кт 377"
    }

    fn norm(&self) -> &str {
        "ПКУ п. 187.8 (дата зобов'язань при ввезенні — дата митної декларації), п. 198.2, 201.12 (податковий кредит — за митною декларацією); Закон № 996-XIV ст. 9 ч. 3 абз. 2"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Податковий кодекс України",
                "п. 187.8",
                2026,
                11,
                1,
            ))
            .also(Basis::verified(
                "Податковий кодекс України",
                "п. 198.2, 201.12",
                2026,
                11,
                1,
            ))
            .also(Basis::verified(
                "Закон № 996-XIV",
                "ст. 9 ч. 3 абз. 2",
                2026,
                4,
                1,
            ))
            .area("mirror")
            .level(Level::L2)
            .gate(Gate::Commit)
            // The register and the entry are written in one loop, so a difference is a defect in
            // chekchek. Every accounting scenario and the 5 demo templates give 0 findings.
            .outcome(Outcome::Bug)
            .since("0.5.0")
            .cost(Cost::PerRecorder)
            .registers(&[CUSTOMS_REGISTER])
            .accounts(&[engine::acc::TAXES.code()])
            .legal_paths(&[crate::documents::codes::CUSTOMS_DECLARATION])
            .violation_scenario(
                "trade/a-customs-declaration-with-an-entry-off-its-register-is-rolled-back",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if doc.doc_type != crate::documents::codes::CUSTOMS_DECLARATION {
            return Ok(());
        }
        let vat = ctx
            .read
            .catalog_by_code("tax", "vat")?
            .map(|t| t.id.to_string());
        let is_vat = |sub: &[Option<String>; 3]| match &vat {
            Some(v) => sub[0].as_deref() == Some(v.as_str()),
            None => true,
        };
        let mut register = Amount::ZERO;
        for m in doc
            .movements
            .iter()
            .filter(|m| m.register == CUSTOMS_REGISTER)
        {
            let v = CustomsVatMove::from_movement(m)?.vat;
            register += if m.sign < 0 { -v } else { v };
        }
        let ledger: Amount = doc
            .entries
            .iter()
            .map(|e| {
                let dr = ctx.chart.is_under(&e.entry.dr, engine::acc::TAXES.code())
                    && is_vat(&e.entry.dr_sub);
                let cr = ctx.chart.is_under(&e.entry.cr, engine::acc::TAXES.code())
                    && is_vat(&e.entry.cr_sub);
                match (dr, cr) {
                    (true, false) => e.entry.amount,
                    (false, true) => -e.entry.amount,
                    _ => Amount::ZERO,
                }
            })
            .sum();
        if register == ledger {
            return Ok(());
        }
        let difference = register - ledger;
        out.push(
            Finding::new(format!(
                "ПДВ митної декларації в регістрі «Митні декларації (ПДВ при імпорті)» не відповідає проводкам Дт 641 (ПДВ): регістр {}, проводки {}, різниця {}",
                engine::format::money(register),
                engine::format::money(ledger),
                engine::format::money(difference),
            ))
            .document(doc.id)
            .magnitude(difference.abs().decimal())
            .details(json!({
                "register": CUSTOMS_REGISTER,
                "resource": "vat",
                "accounts": [engine::acc::TAXES.code()],
                "registerAmount": register,
                "ledgerAmount": ledger,
                "difference": difference,
            }))
            .cause("ПДВ, сплачений на митниці, у регістрі митних декларацій (рядок 11 декларації з ПДВ, ΣМитн ліміту СЕА) розходиться з податковим кредитом на рахунку 641")
            .fix("Перепроведіть митну декларацію; якщо розбіжність лишається, повідомте про помилку програми (Ctrl+Shift+B)"),
        );
        Ok(())
    }
}
