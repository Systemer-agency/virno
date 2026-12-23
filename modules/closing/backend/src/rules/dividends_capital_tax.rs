//! `closing.dividends_paid_capital_tax`: every payment of dividends by a Дія Сіті resident on the
//! special conditions has its tax on withdrawn capital, that is, a posted «Операція, прирівняна до
//! виведення капіталу» based on the payment, with a base not less than the dividends that the
//! payment settles, before the ПДФО and the military levy are withheld.
//!
//! **Basis.** Under ПКУ пп. 135.2.1.1 the object is the dividends «які виплачуються на користь
//! власника корпоративних прав»; under пп. 137.10.4.1 the liability is declared for the year in
//! which «сплачено кошти»; under пп. 170.5.4 the ПДФО and the levy are withheld from the dividends,
//! so the base is the dividends before them; п. 136.8 sets 9 %. The decision (Дт 443 Кт 671) is not
//! the taxable event: a decision in December that is paid in January is taxed in the next year. The
//! dividends of an owner who is himself a Дія Сіті resident on the special conditions are not taxed
//! (пп. 135.2.1.1: «крім …»). The program does not know the status of the participant, so the rule
//! is a warning (`In·Warn`) that the accountant may leave for such a payment.
//!
//! For dividends from the profit of a year partly on the general conditions, the base is the
//! dividends less the reduction by that year's object (ПКУ абз. 2 п. 60 підрозд. 4 розд. XX). The
//! second line of the concept's invariant (Σ of the bases of the payments from a year's profit =
//! max(0, Σ of the payments + paid outside − the object)) holds when every payment has the base
//! `gross − reduction` of [`crate::queries::capital_tax::pre_transition`]. A base above it while
//! the reduction applies is a finding too (the decision got its object after the tax was entered).
//!
//! The payments and their gross dividends come from the port `DividendPayments` (the finance
//! module): without it there is nothing to judge.

use engine::prelude::*;
use engine::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

use super::RPKU;
use crate::documents::capital_withdrawal::WithdrawalHeader;
use crate::domain::format::money;
use crate::queries::capital_tax::CAPITAL_WITHDRAWAL;
use engine::acc;
use engine::typed::FieldSet;
use serde::Serialize;

/// The key of a finding: the payment of dividends.
#[derive(Serialize)]
struct PaymentKey {
    payment: Id,
}

/// A finding's amounts: the dividends paid and the tax base.
#[derive(Serialize)]
struct PaymentDetails {
    payment: Id,
    gross: Amount,
    base: Amount,
    /// The base the payment should have: `gross` less the reduction of п. 60.
    expected: Amount,
    difference: Amount,
}

/// The JSON of a typed record of a finding (the keys in the order of its fields).
fn value<T: Serialize>(record: &T) -> Value {
    // saturate: a typed record of plain fields always serializes
    serde_json::to_value(record).unwrap_or(Value::Null)
}

/// Code of the rule.
pub const CODE: &str = "closing.dividends_paid_capital_tax";

/// See the module documentation.
pub struct DividendsPaidCapitalTax;

impl Invariant for DividendsPaidCapitalTax {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "Виплату дивідендів резидентом Дія Сіті на особливих умовах оподатковано податком на виведений капітал датою виплати"
    }

    fn norm(&self) -> &str {
        "ПКУ пп. 135.2.1.1 (об'єкт — дивіденди, які виплачуються), пп. 137.10.4.1 (зобов'язання — у році, коли сплачено кошти), пп. 170.5.4 (ПДФО і ВЗ утримуються з дивідендів — база до їх утримання), п. 136.8 (9 %)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Податковий кодекс України",
                "пп. 135.2.1.1, пп. 137.10.4.1, п. 135.2",
                RPKU.0,
                RPKU.1,
                RPKU.2,
            ))
            .also(Basis::new("Податковий кодекс України", "п. 136.8"))
            .also(Basis::new(
                "Податковий кодекс України",
                "абз. 2 п. 60 підрозд. 4 розд. XX",
            ))
            .area("closing")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since("0.10.0")
            .cost(Cost::PerOrgPeriod)
            .accounts(&[acc::DIVIDENDS_PAYABLE.code()])
            .legal_paths(&[CAPITAL_WITHDRAWAL])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let read = &ctx.read;
        let Some(port) = read.port::<dyn engine::ports::DividendPayments>() else {
            return Ok(());
        };
        // Uses bounded dates, because the queries compare ISO dates as text.
        // saturate: an area with an open start begins at the first accepted date
        let from = area.from.unwrap_or(kernel::dates::FIRST_ACCEPTED);
        // saturate: an area open at its end runs to the last possible date
        let to = area.to.unwrap_or(kernel::dates::OPEN_END);
        let pre = crate::queries::capital_tax::pre_transition(read, org)?;
        let mut by_payment: Vec<(Id, Date, Amount)> = Vec::new();
        for p in port.payments(read, org, from, to)? {
            match by_payment.iter_mut().find(|(id, _, _)| *id == p.payment) {
                Some(e) => e.2 += p.gross,
                None => by_payment.push((p.payment, p.date, p.gross)),
            }
        }
        for (payment, date, gross) in by_payment {
            if !gross.is_positive() || !read.tax_regime(org, date)?.special_conditions() {
                continue;
            }
            let mut f = DocFilter {
                org: Some(*org),
                types: Some(vec![CAPITAL_WITHDRAWAL.to_string()]),
                status: Some(DocStatus::Posted),
                include_deleted: Some(false),
                ..Default::default()
            };
            f.where_.push(WithdrawalHeader::K.basis.is(payment));
            let docs = read.all_documents(&f)?;
            let base: Amount = docs
                .iter()
                .map(|d| {
                    WithdrawalHeader::read_draft(&d.header)
                        // saturate(body_rule): a damaged document is the finding of `engine.body_matches_structure` with its field
                        .value
                        .base
                        // saturate: an operation without a base yet counts as 0 (posting rejects
                        // it)
                        .unwrap_or_default()
                })
                .sum();
            let reduction = pre.reduction_of(&payment);
            let expected = gross - reduction;
            if base == expected || (base > expected && reduction.is_zero()) {
                continue;
            }
            let title = read
                .document_title(&payment)?
                .unwrap_or_else(|| payment.to_string());
            let message = if base > expected {
                format!(
                    "{title}: база податку на виведений капітал {} більша за базу з урахуванням п. 60 підрозд. 4 розд. XX ПКУ — {} (дивіденди {} мінус зменшення на об'єкт оподаткування року прибутку {})",
                    money(base),
                    money(expected),
                    money(gross),
                    money(reduction)
                )
            } else if docs.is_empty() {
                format!(
                    "{title}: виплачено дивіденди {} (до утримання ПДФО і військового збору), а податку на виведений капітал датою виплати не нараховано",
                    money(gross)
                )
            } else {
                format!(
                    "{title}: виплачено дивіденди {} (до утримання ПДФО і військового збору), а база податку на виведений капітал — {}",
                    money(gross),
                    money(base)
                )
            };
            out.push(
                Finding::new(message)
                    .key(value(&PaymentKey { payment }))
                    .at(date)
                    .magnitude((expected - base).abs().decimal())
                    .cause("Податок на виведений капітал з дивідендів нараховується датою їх виплати (пп. 137.10.4.1 ПКУ), з суми дивідендів до утримання ПДФО і військового збору (п. 135.2 ПКУ)")
                    .fix("Створіть «Операцію з виведення капіталу (Дія Сіті)» на підставі цієї виплати або відкрийте наявну, натисніть «Заповнити» і перепроведіть: дата, учасник, виплата, зменшення за п. 60 і база заповнюються самі з рішень про дивіденди. Якщо учасник — сам резидент Дія Сіті на особливих умовах, податку немає (пп. 135.2.1.1 ПКУ)")
                    .details(value(&PaymentDetails {
                        payment,
                        gross,
                        base,
                        expected,
                        difference: expected - base,
                    }))
                    .document(payment)
                    .link(Link::Document { id: payment }),
            );
        }
        Ok(())
    }
}
