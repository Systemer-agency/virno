//! `engine.tax_entry_on_card_account`: an entry whose «Податки» analytics names a tax is on the
//! account of that tax's card. The card in «Податки та збори» is the only source of the account of
//! a tax (`core_catalogs::tax_settlement`), so the payroll, the closing, a payment, an opening
//! balance and a manual operation all settle a tax on one account: a payment of the military levy
//! closes the levy that was accrued or migrated and never leaves Кт 641 and Дт 642 open. Інструкція
//! № 291, рах. 64: «Аналітичний облік розрахунків за податками й платежами ведеться за їх видами»;
//! the card gives the sub-account of each kind (`TaxAccountRule`).

use serde::Serialize;
use std::collections::HashMap;

use super::links::value as value_of;
use crate::core_catalogs::{settlement_of, tax_account_scope};
use crate::error::Result;
use crate::kinds::Tax;
use crate::platform::integrity::{
    Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RecorderData,
    RuleMeta,
};
use crate::typed::Kind;

/// The code of `engine.tax_entry_on_card_account`.
pub const TAX_ENTRY_ON_CARD_ACCOUNT: &str = "engine.tax_entry_on_card_account";

/// `engine.tax_entry_on_card_account`.
pub struct TaxEntryOnCardAccount;

/// What a tax card says, read once per check run: its name and its account, or why it has no
/// account.
enum Card {
    Account { name: String, account: String },
    Broken { text: String },
}

impl Invariant for TaxEntryOnCardAccount {
    fn code(&self) -> &str {
        TAX_ENTRY_ON_CARD_ACCOUNT
    }

    fn label(&self) -> &str {
        "Податок ведеться на рахунку своєї картки в довіднику «Податки та збори»"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291, рах. 64 (641 — податки, 642 — збори; аналітичний облік — за видами податків і платежів), рах. 65 (651 — єдиний внесок)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Інструкція № 291",
                "рах. 64, 65",
                2026,
                12,
                12,
            ))
            .area("entry")
            .level(Level::L1)
            .gate(Gate::Commit)
            .outcome(Outcome::Business)
            .since("0.21.0")
            .cost(Cost::PerRecorder)
            .accounts(&tax_account_scope(&[]))
            .legal_paths(&["manual_operation", "opening_balance"])
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let mut cards: HashMap<String, Card> = HashMap::new();
        for e in &doc.entries {
            for (side, account, subs) in [
                ("Дт", &e.entry.dr, &e.entry.dr_sub),
                ("Кт", &e.entry.cr, &e.entry.cr_sub),
            ] {
                let Some(tax) = ctx
                    .chart
                    .get(account)
                    .and_then(|a| a.subconto_index(Tax::CODE))
                    .and_then(|i| subs[i].clone())
                    .filter(|v| !v.is_empty())
                else {
                    continue;
                };
                if !cards.contains_key(&tax) {
                    // A value that is not an ID or not an item is for the analytics type rule
                    // (`engine.entry_subconto_type`), not for this one.
                    let Ok(id) = kernel::Id::parse(&tax) else {
                        continue;
                    };
                    let card = match ctx.read.catalog_item_opt(&id)? {
                        Some(item) => match settlement_of(&item) {
                            Ok(s) => Card::Account {
                                name: item.name.clone(),
                                account: s.account().to_string(),
                            },
                            Err(e) => Card::Broken {
                                text: e.to_string(),
                            },
                        },
                        None => continue,
                    };
                    cards.insert(tax.clone(), card);
                }
                let text = match &cards[&tax] {
                    Card::Account { account: card, .. } if ctx.chart.is_under(account, card) => {
                        continue;
                    }
                    Card::Account {
                        name,
                        account: card,
                    } => format!(
                        "Проводка Дт {} Кт {}: {side} {account} — податок «{name}» ведеться на рахунку {card} (картка в довіднику «Податки та збори»)",
                        e.entry.dr, e.entry.cr
                    ),
                    Card::Broken { text } => format!(
                        "Проводка Дт {} Кт {}: {side} {account} — {text}",
                        e.entry.dr, e.entry.cr
                    ),
                };
                out.push(
                    Finding::new(text)
                        .key(value_of(&SideKey {
                            account,
                            side,
                            line: e.line_no,
                        }))
                        .details(value_of(&SideFigures {
                            account,
                            side,
                            tax: &tax,
                            amount: e.entry.amount,
                        }))
                        .cause("Рахунок податку задає картка податку: нарахування, утримання, сплата й залишок одного податку мають бути на одному рахунку, інакше сплата не закриває борг")
                        .fix("Проведіть податок на рахунку з його картки або змініть рахунок розрахунків у картці податку (Адміністрування → Довідники → Податки та збори)"),
                );
            }
        }
        Ok(())
    }
}

/// The key of a side of an entry.
#[derive(Serialize)]
struct SideKey<'a> {
    account: &'a str,
    side: &'a str,
    line: i64,
}

/// The details of an `engine.tax_entry_on_card_account` finding.
#[derive(Serialize)]
struct SideFigures<'a> {
    account: &'a str,
    side: &'a str,
    tax: &'a str,
    amount: kernel::Amount,
}
