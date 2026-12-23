//! Rules on the subconto values of entries (L1 «структурні»):
//!
//! * `engine.entry_subconto_type`: a subconto value is an existing item of the catalog of its kind
//!   (a document for a kind without a catalog: «Документи розрахунків»). The analytics of an
//!   account is the system of analytical accounts that the enterprise defines (Закон № 996-XIV
//!   ст. 8 ч. 5); a record in it rests on a primary document of the operation (Положення № 88
//!   п. 1.3), so a value that names nothing records no analytics;
//! * `engine.entry_subconto_same_org`: an item of a catalog kept per organization (bank account,
//!   cash desk, contract, division, fixed asset, vehicle, employee) is an item of the entry's
//!   organization, and a contract belongs to the counterparty of the same side (an organization
//!   keeps its own books: Закон № 996-XIV ст. 4, принцип автономності, **(unverified:**
//!   застосовність**)**).
//!
//! Both rules judge the entries of a recorder before the commit, for every writer (a document, a
//! calculator, a closing step), and differentially: a reposted document keeps an old finding
//! without being blocked by it. An accountant who types a subconto («Ручна операція», «Введення
//! залишків», «Інша операція») gets the field error from the validation of the document (1001: the
//! field's choice list filters by type, organization and counterparty) before the entries are
//! written, so the rules report only what a program wrote.

use crate::acc;
use serde::Serialize;

use super::links::value as value_of;

use super::{REDACTION_996, SINCE};
use crate::error::Result;
use crate::platform::integrity::{
    Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RecorderData,
    RuleMeta,
};

/// A side of an entry with its subconto: the text of the entry, the side, the account, the
/// values.
struct Side<'e> {
    title: String,
    side: &'static str,
    account: &'e str,
    subs: &'e [Option<String>; 3],
}

fn sides(doc: &RecorderData) -> Vec<Side<'_>> {
    let mut out = Vec::new();
    for e in &doc.entries {
        let title = format!(
            "Проводка Дт {} Кт {}",
            if e.entry.dr.is_empty() {
                "—"
            } else {
                &e.entry.dr
            },
            if e.entry.cr.is_empty() {
                "—"
            } else {
                &e.entry.cr
            }
        );
        for (side, account, subs) in [
            ("Дт", &e.entry.dr, &e.entry.dr_sub),
            ("Кт", &e.entry.cr, &e.entry.cr_sub),
        ] {
            if !account.is_empty() {
                out.push(Side {
                    title: title.clone(),
                    side,
                    account,
                    subs,
                });
            }
        }
    }
    out
}

/// `engine.entry_subconto_type`.
pub struct EntrySubcontoType;

impl Invariant for EntrySubcontoType {
    fn code(&self) -> &str {
        "engine.entry_subconto_type"
    }

    fn label(&self) -> &str {
        "Аналітика проводки — об'єкт довідника свого виду"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 8 ч. 5 (система аналітичного обліку); Положення № 88 п. 1.3 (записи — на підставі первинних документів)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_996;
        RuleMeta::of(self)
            .norm(Basis::verified("Закон № 996-XIV", "ст. 8 ч. 5", y, m, d))
            .also(Basis::verified("Положення № 88", "п. 1.3", 2023, 3, 9))
            .area("entry")
            .level(Level::L1)
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerRecorder)
            .accounts(&[crate::platform::integrity::ANY_ACCOUNT])
            .legal_paths(&["manual_operation", "opening_balance"])
            .violation_test("engine/crates/engine/tests/it/integrity_core_rules.rs::a_subconto_of_another_catalog_is_rolled_back")
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let app = ctx.read.app();
        for s in sides(doc) {
            let Some(acc) = ctx.chart.get(s.account) else {
                continue;
            };
            for (i, value) in s.subs.iter().enumerate() {
                let Some(value) = value.as_deref().filter(|v| !v.is_empty()) else {
                    continue;
                };
                // More values than kinds is `check_entry`'s error (`entry_subconto_count`).
                let Some(kind) = acc.subconto.get(i) else {
                    continue;
                };
                let Some(def) = app.subconto_kind(kind) else {
                    continue;
                };
                // A kind whose catalog no module of the application registers cannot be judged.
                if def
                    .ref_type
                    .as_deref()
                    .is_some_and(|t| app.catalog_meta(t).is_none())
                {
                    continue;
                }
                let found = ctx.item_ref(value)?;
                let ok = match (&def.ref_type, &found) {
                    (Some(t), Some(r)) => r.catalog.as_deref() == Some(t.as_str()),
                    (None, Some(r)) => r.catalog.is_none(),
                    (_, None) => false,
                };
                if ok {
                    continue;
                }
                let what = match (&found, &def.ref_type) {
                    (None, _) => "такого об'єкта немає".to_string(),
                    (Some(r), Some(_)) => {
                        let other = r
                            .catalog
                            .as_deref()
                            .and_then(|c| app.catalog_meta(c))
                            .map_or_else(|| "документ".to_string(), |m| m.label.clone());
                        format!("це об'єкт довідника «{other}»")
                    }
                    (Some(_), None) => "це не документ".to_string(),
                };
                out.push(
                    Finding::new(format!(
                        "{}: аналітика «{}» рахунку {} {} — «{}»: {what}",
                        s.title,
                        def.label,
                        s.side,
                        s.account,
                        ctx.name(value)
                    ))
                    .key(value_of(&SubcontoKey {
                        account: &s.account,
                        kind: &kind,
                        value: &value,
                    }))
                    .details(value_of(&TypeFigures {
                        account: &s.account,
                        side: &s.side,
                        kind: &kind,
                        value: &value,
                        expected: &def.ref_type,
                        found: found.as_ref().map(|r| r.catalog.clone()),
                    })),
                );
            }
        }
        Ok(())
    }
}

/// `engine.entry_subconto_same_org`.
pub struct EntrySubcontoSameOrg;

impl Invariant for EntrySubcontoSameOrg {
    fn code(&self) -> &str {
        "engine.entry_subconto_same_org"
    }

    fn label(&self) -> &str {
        "Аналітика проводки — тієї самої організації, договір — того самого контрагента"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 4 (принцип автономності), ст. 8 ч. 5 (система аналітичного обліку підприємства) (застосовність норми ще звіряємо)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_996;
        RuleMeta::of(self)
            .norm(Basis::new("Закон № 996-XIV", "ст. 4 (автономність)"))
            .also(Basis::verified("Закон № 996-XIV", "ст. 8 ч. 5", y, m, d))
            .area("entry")
            .level(Level::L1)
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerRecorder)
            .accounts(&[crate::platform::integrity::ANY_ACCOUNT])
            .legal_paths(&["manual_operation", "opening_balance"])
            .violation_test(
                "engine/crates/engine/tests/it/integrity_core_rules.rs::a_contract_of_another_organization_or_counterparty_is_rolled_back",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let app = ctx.read.app();
        for s in sides(doc) {
            let Some(acc) = ctx.chart.get(s.account) else {
                continue;
            };
            let counterparty = acc
                .subconto_index("counterparty")
                .and_then(|i| s.subs[i].as_deref())
                .filter(|v| !v.is_empty());
            for (i, value) in s.subs.iter().enumerate() {
                let Some(value) = value.as_deref().filter(|v| !v.is_empty()) else {
                    continue;
                };
                let Some(kind) = acc.subconto.get(i) else {
                    continue;
                };
                let Some(item) = ctx.item_ref(value)? else {
                    continue;
                };
                let Some(catalog) = item.catalog.as_deref() else {
                    continue;
                };
                let scoped = app.catalog_meta(catalog).is_some_and(|m| m.org_scoped);
                if scoped && let Some(org) = item.org.filter(|o| *o != doc.org) {
                    out.push(
                        Finding::new(format!(
                            "{}: аналітика рахунку {} {} — «{}» належить організації «{}», а проводка — організації «{}»",
                            s.title,
                            s.side,
                            s.account,
                            ctx.name(value),
                            ctx.name(&org.to_string()),
                            ctx.name(&doc.org.to_string())
                        ))
                        .key(value_of(&SubcontoKey {
                            account: &s.account,
                            kind: &kind,
                            value: &value,
                        }))
                        .details(value_of(&OrgFigures {
                            account: &s.account,
                            side: &s.side,
                            kind: &kind,
                            value: &value,
                            item_org: &org,
                            entry_org: doc.org,
                        })),
                    );
                }
                if catalog == "contract"
                    && let (Some(cp), Some(of_contract)) =
                        (counterparty, item.counterparty.as_deref())
                    && !of_contract.is_empty()
                    && of_contract != cp
                {
                    out.push(
                        Finding::new(format!(
                            "{}: договір «{}» на рахунку {} {} укладено з контрагентом «{}», а аналітика «Контрагенти» — «{}»",
                            s.title,
                            ctx.name(value),
                            s.side,
                            s.account,
                            ctx.name(of_contract),
                            ctx.name(cp)
                        ))
                        .key(value_of(&ContractKey {
                            account: &s.account,
                            kind: "contract",
                            value: &value,
                            counterparty: &cp,
                        }))
                        .details(value_of(&ContractFigures {
                            account: &s.account,
                            side: &s.side,
                            contract: &value,
                            contract_counterparty: &of_contract,
                            counterparty: &cp,
                        })),
                    );
                }
            }
        }
        Ok(())
    }
}

/// The code of the required analytics rule.
pub const ENTRY_REQUIRED_SUBCONTO: &str = "engine.entry_required_subconto";
/// The account groups the rule reads: the class 2 ("2"), money 30, 31, the settlements 36, 37,
/// 63, 66, 68 (Інструкція № 291).
const REQUIRED_SUBCONTO_ACCOUNTS: &[&str] = &[
    "2",
    acc::CASH.code(),
    acc::BANK_ACCOUNTS.code(),
    acc::CUSTOMERS.code(),
    acc::OTHER_DEBTORS_GROUP.code(),
    acc::SUPPLIERS_GROUP.code(),
    acc::EMPLOYEE_PAYMENTS.code(),
    acc::OTHER_SETTLEMENTS.code(),
];

/// The analytics the law names for an account: the subconto kinds that an entry side on `account`
/// must fill, limited to those the account carries. Інструкція № 291: 36 — «за кожним покупцем та
/// замовником», 37 — «за кожним дебітором», 63 — «за кожним постачальником», 68 — «за організаціями
/// й особами» (контрагент; a contract is the key of the settlements only on the accounts that the
/// `settlements` mirror keeps, and the mirror requires it itself); 372 — за кожною підзвітною
/// особою, 66 — «за кожним працівником»; МР № 2 п. 5.3 — запаси «у розрізі місць зберігання… та
/// видів запасів» (номенклатура, склад) on the stock accounts at cost (23 and 24 are production and
/// defects, not stock kept per warehouse; 282 / 285 of a shop kept by sum have no item by design);
/// 30, 31 — каса чи рахунок у банку (ключ регістру `cash`, Закон № 996-XIV ст. 8 ч. 5); 643 — «вид
/// залишку ПДВ» (the analytics the enterprise sets, І291 розд. I: the VAT control and the sign rule
/// read it). The cash flow item is not here: it classifies the statement of cash flows, the
/// statements infer it from the corresponding account, and the year closing warns about a blank one
/// (a diagnostic).
pub fn required_kinds(chart: &crate::accounts::Chart, account: &str) -> Vec<&'static str> {
    let Some(acc) = chart.get(account) else {
        return Vec::new();
    };
    let under = |a: crate::acc::AnyAccount| chart.is_under(account, a.code());
    let kinds: &[&'static str] = if under(crate::acc::ACCOUNTABLE_PERSONS.any())
        || under(crate::acc::EMPLOYEE_PAYMENTS.any())
    {
        &["employee"]
    } else if crate::acc::SETTLEMENTS_WITH_COUNTERPARTIES
        .members()
        .iter()
        .copied()
        .any(under)
    {
        &["counterparty"]
    } else if crate::accounting::stock::register::is_stock_account(chart, account) {
        &["item", "warehouse"]
    } else if under(crate::acc::CASH.any()) {
        &["cash_desk"]
    } else if under(crate::acc::BANK_ACCOUNTS.any()) {
        &["bank_account"]
    } else if under(crate::acc::VACATION_PROVISION.any()) {
        // The expense item says which part of the vacation provision this is: the vacation pay or
        // the ESV on it (the item «Заробітна плата» / «Єдиний соціальний внесок»). The inventory of
        // 31.12 corrects each part by its balance (НП(С)БО 11 п. 13, 17).
        &["expense_item"]
    } else if under(crate::acc::TAX_LIABILITIES.any()) {
        // «Вид залишку ПДВ»: the VAT control compares the kind of the balance and the sign rule
        // judges it, so an entry of 643 without it has no analytics.
        &[crate::accounting::vat::balance_kind::VAT_BALANCE_KIND]
    } else {
        &[]
    };
    kinds
        .iter()
        .copied()
        .filter(|k| acc.subconto_index(k).is_some())
        .collect()
}

/// The required kinds ([`required_kinds`]) that a side leaves blank, each with its 0-based subconto
/// position on the account.
pub fn missing_kinds(
    chart: &crate::accounts::Chart,
    account: &str,
    subs: &[Option<String>; 3],
) -> Vec<(&'static str, usize)> {
    let Some(acc) = chart.get(account) else {
        return Vec::new();
    };
    // `required_kinds` returns only the kinds the account carries.
    required_kinds(chart, account)
        .into_iter()
        .filter_map(|k| acc.subconto_index(k).map(|i| (k, i)))
        .filter(|(_, i)| subs[*i].as_deref().is_none_or(str::is_empty))
        .collect()
}

/// `engine.entry_required_subconto`: every entry side fills the analytics that the law names for
/// its account ([`required_kinds`]). For a side typed by the accountant, the validation of its
/// document returns the field error before the entries are written (1001,
/// `register_side::side_problems`); the rule reports what a program wrote (1008).
pub struct EntryRequiredSubconto;

impl Invariant for EntryRequiredSubconto {
    fn code(&self) -> &str {
        ENTRY_REQUIRED_SUBCONTO
    }

    fn label(&self) -> &str {
        "Обов'язкову аналітику проводки заповнено"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291 рах. 36, 37, 63, 66, 68 (аналітичний облік за кожним контрагентом, працівником); МР з бухгалтерського обліку запасів № 2 п. 5.3 (за місцями зберігання і видами запасів); Закон № 996-XIV ст. 8 ч. 5, ст. 9 ч. 3 абз. 2"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_996;
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Інструкція № 291",
                "рах. 36, 37, 63, 66, 68",
                2025,
                12,
                23,
            ))
            .also(Basis::verified(
                "Методичні рекомендації з бухгалтерського обліку запасів, наказ Мінфіну від 10.01.2007 № 2",
                "п. 5.3",
                2022,
                10,
                18,
            ))
            .also(Basis::verified("Закон № 996-XIV", "ст. 8 ч. 5", y, m, d))
            .also(Basis::verified(
                "Закон № 996-XIV",
                "ст. 9 ч. 3 абз. 2",
                y,
                m,
                d,
            ))
            .area("entry")
            .level(Level::L1)
            .gate(Gate::Commit)
            // BUG (1008) for what a program writes; a side typed by the accountant (a manual
            // operation, an opening row, «Інша операція») gets 1001 on its field before the entries
            // are written (`register_side::side_problems`).
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerRecorder)
            .accounts(REQUIRED_SUBCONTO_ACCOUNTS)
            .legal_paths(&["manual_operation", "opening_balance"])
            .violation_test("engine/crates/engine/tests/it/integrity_mirrors.rs::an_entry_without_its_required_subconto_is_found")
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let app = ctx.read.app();
        for s in sides(doc) {
            for (kind, _) in missing_kinds(&ctx.chart, s.account, s.subs) {
                // saturate: a kind of analytics the application has not is named by its code
                let label = app.subconto_kind(kind).map_or(kind, |k| k.label.as_str());
                out.push(
                    Finding::new(format!(
                        "{}: на рахунку {} {} не заповнено аналітику «{label}» — аналітичний облік рахунку ведеться за ним",
                        s.title, s.side, s.account
                    ))
                    .key(value_of(&RequiredKey {
                        account: &s.account,
                        side: &s.side,
                        kind: &kind,
                    }))
                    .details(value_of(&RequiredKey {
                        account: &s.account,
                        side: &s.side,
                        kind: &kind,
                    })),
                );
            }
        }
        Ok(())
    }
}

/// The key of a subconto value of an entry.
#[derive(Serialize)]
struct SubcontoKey<'a, A: Serialize + ?Sized, K: Serialize + ?Sized, V: Serialize + ?Sized> {
    account: &'a A,
    kind: &'a K,
    value: &'a V,
}

/// The details of an `engine.entry_subconto_type` finding.
#[derive(Serialize)]
struct TypeFigures<'a, A, S, K, V, E, F>
where
    A: Serialize + ?Sized,
    S: Serialize + ?Sized,
    K: Serialize + ?Sized,
    V: Serialize + ?Sized,
    E: Serialize + ?Sized,
    F: Serialize,
{
    account: &'a A,
    side: &'a S,
    kind: &'a K,
    value: &'a V,
    expected: &'a E,
    found: F,
}

/// The details of an `engine.entry_subconto_same_org` finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OrgFigures<'a, A, S, K, V, O, R>
where
    A: Serialize + ?Sized,
    S: Serialize + ?Sized,
    K: Serialize + ?Sized,
    V: Serialize + ?Sized,
    O: Serialize + ?Sized,
    R: Serialize,
{
    account: &'a A,
    side: &'a S,
    kind: &'a K,
    value: &'a V,
    item_org: &'a O,
    entry_org: R,
}

/// The key of a finding about a contract of another counterparty.
#[derive(Serialize)]
struct ContractKey<'a, A: Serialize + ?Sized, V: Serialize + ?Sized, C: Serialize + ?Sized> {
    account: &'a A,
    kind: &'static str,
    value: &'a V,
    counterparty: &'a C,
}

/// The details of a finding about a contract of another counterparty.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ContractFigures<'a, A, S, V, O, C>
where
    A: Serialize + ?Sized,
    S: Serialize + ?Sized,
    V: Serialize + ?Sized,
    O: Serialize + ?Sized,
    C: Serialize + ?Sized,
{
    account: &'a A,
    side: &'a S,
    contract: &'a V,
    contract_counterparty: &'a O,
    counterparty: &'a C,
}

/// The key and details of an `engine.entry_required_subconto` finding.
#[derive(Serialize)]
struct RequiredKey<'a, A: Serialize + ?Sized, S: Serialize + ?Sized, K: Serialize + ?Sized> {
    account: &'a A,
    side: &'a S,
    kind: &'a K,
}
