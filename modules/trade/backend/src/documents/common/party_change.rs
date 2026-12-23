//! What the documents that replace a party to an obligation share: «Переведення боргу»
//! (`trade.debt_transfer`), «Відступлення права вимоги» (`trade.claim_assignment`) and
//! «Правонаступництво» (`trade.succession`). A document entered «на підставі» keeps the party of
//! its base, and the party to an obligation changes only through a document made for that change.
//!
//! The obligation stays the same and only its party changes (ЦКУ ст. 514: the new creditor takes
//! the rights «в обсязі і на умовах, що існували на момент переходу цих прав»; ст. 520, 522: the
//! new debtor takes the same debt with the objections of the original one; ст. 262: the limitation
//! period runs on). So the balance keeps its account **(unverified)** and carries the first event
//! of VAT with it (`engine::settlements::transfer`, `engine::vat::cover::Cover::transfer`). The
//! replacement itself is not an object of VAT (пп. 196.1.5 ПКУ — відступлення права вимоги,
//! переведення боргу; пп. 196.1.7 — реорганізація), and the tax invoice of the supply stays with
//! its buyer (пп. «д» п. 201.1 ПКУ).
//!
//! **Advances.** A succession moves both the advance received and our advance (ЦКУ ст. 104:
//! everything passes to the successor). By an agreement only the advance received moves, through
//! «Відступлення права вимоги» ([`super::super::claim_assignment::AssignmentRole::AdvanceDebtor`]:
//! the buyer assigned its claim to the goods). The supplier adjusts nothing: the liability arose on
//! the advance (п. 187.1 ПКУ), a replacement of the buyer is none of the grounds of an adjustment
//! (п. 192.1), the tax invoice on the advance stays with the original buyer, and the new one has no
//! tax credit for it (п. 198.6). Our advance to a supplier (371 / 644) does not move to another
//! supplier or buyer. Instead, we assign our right to the goods by «Відступлення права вимоги» with
//! a separate role ([`super::super::claim_assignment::AssignmentRole::AdvanceAssignor`]): the
//! advance leaves the books, and its tax credit is compensated by the liabilities of пп. «а»
//! п. 198.5 ПКУ. «Переведення боргу» rejects it (there is no debt). Only hryvnia contracts with
//! residents are supported.

use engine::format;
use engine::kinds::{Contract, Counterparty};
use engine::prelude::*;
use engine::settlements::{Balance, Deal, Side};
use engine::typed::{Ref, TypedRow};

use crate::documents::claim_assignment::AssignmentRole;

/// The error message for a currency contract or a nonresident party.
const HRYVNIA_RESIDENT: &str = "Заміну сторони зобов'язання програма поки оформлює лише за гривневими договорами з резидентами: валютний борг має свій курс і курсові різниці за договором (НП(С)БО 21)";

/// A currency contract or a nonresident party of `deal` refused on `field`.
pub(crate) fn hryvnia_resident(deal: &Deal, field: &str, errors: &mut Vec<FieldError>) {
    if deal.foreign() || deal.nonresident {
        errors.push(FieldError::new(field, HRYVNIA_RESIDENT));
    }
}

/// The amount is above zero.
pub(crate) fn positive(amount: Option<Amount>, field: &str, label: &str) -> Option<FieldError> {
    (!amount.is_some_and(Amount::is_positive))
        .then(|| FieldError::new(field, format!("{label} має бути більшою за нуль")))
}

/// Checks that the debt of a contract (`balance`, before the document) is at least `amount`. An
/// advance is not a debt (the advance of a buyer moves by «Відступлення права вимоги» with a
/// separate role; our advance to a supplier does not move by an agreement), and the new party takes
/// no more than there was (ЦКУ ст. 514, 520).
pub(crate) fn within_debt(
    amount: Amount,
    balance: &Balance,
    side: Side,
    field: &str,
) -> Option<FieldError> {
    let whose = match side {
        Side::Customer => "борг покупця",
        Side::Supplier => "наша заборгованість постачальнику",
    };
    if balance.advance().is_positive() {
        let advance = format::amount(balance.advance());
        return Some(FieldError::new(
            field,
            match side {
                Side::Customer => format!(
                    "За договором на дату документа не борг, а аванс покупця {advance}: якщо покупець відступив право на товар новому покупцю, оформіть «Відступлення права вимоги» з роллю «{}»; за реорганізації контрагента — «Правонаступництво»",
                    AssignmentRole::AdvanceDebtor.label()
                ),
                Side::Supplier => format!(
                    "За договором на дату документа не борг, а наш аванс постачальнику {advance}: аванс, сплачений постачальнику, через заміну сторони за правочином не переноситься — поверніть або зарахуйте його; якщо право на товар за авансом ми відступили новому покупцю, оформіть «Відступлення права вимоги» з роллю «{}»; за реорганізації контрагента — «Правонаступництво»",
                    AssignmentRole::AdvanceAssignor.label()
                ),
            },
        ));
    }
    (amount > balance.debt()).then(|| {
        FieldError::new(
            field,
            format!(
                "Сума {} більша, ніж {whose} за договором на дату документа ({})",
                format::amount(amount),
                format::amount(balance.debt())
            ),
        )
    })
}

/// Checks that our advance to a supplier (`balance`, before the document) is at least `amount` and
/// that the balance is not a debt: the new buyer takes the right to the goods for no more than we
/// paid (ЦКУ ст. 514).
pub(crate) fn within_paid_advance(
    amount: Amount,
    balance: &Balance,
    field: &str,
) -> Option<FieldError> {
    if balance.debt().is_positive() {
        return Some(FieldError::new(
            field,
            format!(
                "За договором на дату документа не аванс, а наша заборгованість постачальнику {}: право на товар відступають лише за сплаченим авансом; наш борг переносить «Переведення боргу»",
                format::amount(balance.debt())
            ),
        ));
    }
    if !balance.advance().is_positive() {
        return Some(FieldError::new(
            field,
            "За договором на дату документа немає сплаченого нами авансу постачальнику: право на товар відступають лише за сплаченим авансом",
        ));
    }
    (amount > balance.advance()).then(|| {
        FieldError::new(
            field,
            format!(
                "Сума {} більша за наш аванс постачальнику за договором на дату документа ({})",
                format::amount(amount),
                format::amount(balance.advance())
            ),
        )
    })
}

/// Checks that the advance of a buyer (`balance`, before the document) is at least `amount` and
/// that the balance is not a debt: the new buyer takes no more than was paid (ЦКУ ст. 514).
pub(crate) fn within_advance(amount: Amount, balance: &Balance, field: &str) -> Option<FieldError> {
    if balance.debt().is_positive() {
        return Some(FieldError::new(
            field,
            format!(
                "За договором на дату документа не аванс, а борг покупця {}: його переносить «Переведення боргу» або «Відступлення права вимоги» з роллю первісного кредитора",
                format::amount(balance.debt())
            ),
        ));
    }
    (amount > balance.advance()).then(|| {
        FieldError::new(
            field,
            format!(
                "Сума {} більша за аванс покупця за договором на дату документа ({})",
                format::amount(amount),
                format::amount(balance.advance())
            ),
        )
    })
}

/// Checks that the contract taking over an advance has no debt on the date. Otherwise the advance
/// would settle it, which is a netting the parties did not agree on, not a replacement of the
/// buyer.
pub(crate) fn no_debt(balance: &Balance, field: &str) -> Option<FieldError> {
    balance.debt().is_positive().then(|| {
        FieldError::new(
            field,
            format!(
                "За цим договором на дату документа є борг {}: аванс, що переходить, оформіть за окремим договором нового покупця",
                format::amount(balance.debt())
            ),
        )
    })
}

/// Moves the VAT of an advance along with it (`from` → `to` of `side`): the liability on 643 of an
/// advance received (Дт 643 `to` Кт 643 `from`), the tax credit on 644 of an advance issued (Дт 644
/// `from` Кт 644 `to`). It moves as much as the contract `from` holds, at most the VAT of the
/// advance (the VAT of an advance follows the advance).
pub(crate) fn advance_vat(
    ctx: &PostingCtx<'_>,
    side: Side,
    from: &Deal,
    to: &Deal,
    vat: Amount,
    content: &str,
    set: &mut MovementSet,
) -> Result<()> {
    let (account, vat_account) = match side {
        Side::Customer => (
            engine::acc::TAX_LIABILITIES.code(),
            engine::acc::TAX_LIABILITIES.account(),
        ),
        Side::Supplier => (
            engine::acc::TAX_CREDIT.code(),
            engine::acc::TAX_CREDIT.account(),
        ),
    };
    // The VAT of an advance passes as «ПДВ авансу» on both sides, at most the balance of that kind
    // of the original party: a decrease waiting for its adjustment and the goods at an agent stay
    // with the contract of the tax invoice they belong to.
    let kind = match side {
        Side::Customer => Some(engine::vat::balance_kind::kind_id(
            ctx,
            engine::vat::Kind643::Advance,
        )?),
        Side::Supplier => None,
    };
    let mut query = AccountQuery::new(account)
        .sub(0, from.counterparty)
        .sub(1, from.contract);
    if let Some(k) = &kind {
        query = query.sub(2, k);
    }
    let held = ctx.account_net(&query)?;
    // 643 holds the liability for an advance received as a debit balance, and 644 the credit for an
    // advance issued (its registered tax invoice) as a credit balance.
    let (amount, (dr, cr)) = match side {
        Side::Customer => (held.min_of(vat), (to, from)),
        Side::Supplier => ((-held).min_of(vat), (from, to)),
    };
    if amount.is_positive() {
        let subs = |d: &Deal| -> Vec<String> {
            d.parties()
                .iter()
                .map(ToString::to_string)
                .chain(kind.clone())
                .collect()
        };
        set.entry(
            GlEntry::between(vat_account.clone(), vat_account, amount)
                .dr_subs(subs(dr))
                .cr_subs(subs(cr))
                .content(format!("ПДВ авансу, {content}")),
        );
    }
    Ok(())
}

/// Checks that the contract taking over a debt has no advance on the date: an advance there is the
/// first event of future supplies to that party (п. 187.1 «а» ПКУ), not a payment of the debt taken
/// over.
pub(crate) fn no_advance(balance: &Balance, field: &str) -> Option<FieldError> {
    balance.advance().is_positive().then(|| {
        FieldError::new(
            field,
            format!(
                "За цим договором на дату документа є аванс {}: борг, що переходить, оформіть за окремим договором нової сторони",
                format::amount(balance.advance())
            ),
        )
    })
}

/// The subconto of an other-settlements account (377, 685): the counterparty and, if given, the
/// contract (Інструкція № 291).
pub(crate) fn other_subs(
    counterparty: Ref<Counterparty>,
    contract: Option<Ref<Contract>>,
) -> Vec<String> {
    let mut subs = vec![counterparty.to_string()];
    if let Some(c) = contract {
        subs.push(c.to_string());
    }
    subs
}

/// Checks the contract of a party to other settlements (377 / 685): if one is given, it must be a
/// contract of that counterparty.
pub(crate) fn other_contract(
    ctx: &dyn PostingReads,
    counterparty: Ref<Counterparty>,
    contract: Option<Ref<Contract>>,
    field: &str,
    errors: &mut Vec<FieldError>,
) -> Result<Option<Ref<Contract>>> {
    let Some(c) = contract else {
        return Ok(None);
    };
    let item = ctx.catalog_item_of(
        <engine::kinds::Contract as engine::typed::Kind>::CODE,
        &c.id(),
    )?;
    let owner = item
        .data
        .read(engine::core_catalogs::ContractData::F.counterparty)?
        .map(|r| r.id());
    if owner != Some(counterparty.id()) {
        errors.push(FieldError::new(
            field,
            format!(
                "Договір «{}» укладено з іншим контрагентом. Оберіть договір контрагента «{}».",
                item.name,
                ctx.repr(&counterparty.to_string())?
            ),
        ));
    }
    Ok(Some(c))
}

/// Returns the messages of a validation error; any other error is passed back.
pub(crate) fn validation_messages(e: Error) -> Result<Vec<FieldError>> {
    if let Error::Validation { messages } = e {
        Ok(messages)
    } else {
        Err(e)
    }
}
