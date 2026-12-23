//! «Облік витрат»: expenses by elements (class 8) alongside expenses by functions (23 and class 9),
//! under the scheme of the accounting policy ([`scheme`], `policy.costs.scheme`). The principle:
//! with classes 8 and 9, every operating expense is first posted Дт 80–84, and the month closing
//! writes it off Дт 23 / 91–94 Кт 80–84, before the allocation of 91 and the costing of 23. After
//! the closing, 80–84 have no balance (Інструкція № 291 клас 8 абз. 5 «з щомісячним списанням
//! сальдо»); otherwise the closing is impossible. Class 8 is written off only to 23 and 91–94,
//! never to 90 or 79. The cost of sales (90), the financial and other expenses (95–97) and the cost
//! of stocks sold (943, [`element::BYPASS_ACCOUNTS`]) do not go through class 8; the allocation of
//! 91 to 23 / 90 is an internal transfer and never goes through class 8.
//!
//! * [`transform`]: the transformation of the ledger write path. A module keeps posting «Дт 92
//!   (стаття) Кт 661», and the core writes «Дт 811 (стаття) Кт 661» with 92 as the origin of the
//!   entry ([`crate::gl::GlEntry::origin`]). A closing step's entry is written as the pair «Дт 811
//!   Кт 661, Дт 92 Кт 811» in one go (its month is being closed). Modules stay unchanged;
//! * [`element`]: the element and the class 8 sub-account of an expense (НП(С)БО 16 пп. 21–26, the
//!   expense item's `costElement`);
//! * [`mapping`]: «Відповідність витрат класу 8», the function account of a class 8 expense without
//!   an origin (a manual operation, a document posted straight to 80–84);
//! * the closing step «Списання рахунків класу 8» (`class8_writeoff`,
//!   [`crate::accounting::closing::steps::Class8Writeoff`]) and the rule `engine.class8_closed`
//!   ([`crate::accounting::closing::sign_rules::CLASS8`]).
//!
//! Norms: Інструкція № 291 (наказ Мінфіну від 30.11.1999 № 291), розд. I абз. 6 (ред. наказу № 226
//! від 31.05.2019), клас 8 абз. 4–5, рахунки 80–84 (85 виключено наказом № 148 від 26.05.2022)
//! ([z0893-99](https://zakon.rada.gov.ua/laws/show/z0893-99)); МР № 635 п. 2.1, 2.8; НП(С)БО 16
//! «Витрати»; НП(С)БО 1, форма № 2 розділ III.

pub mod element;
pub mod invariants;
pub mod mapping;
pub mod scheme;

pub use element::{
    Class8Account, Class8Element, CostElement, class8_account, class8_account_with, cost_element,
    is_expense_by_element,
};
pub use mapping::{
    COST_MAPPING, Mapped, MappingChange, MappingRow, function_account, history, in_force,
    set_mapping,
};

/// The code of the processor «Відповідність витрат класу 8»: its methods name it in their `ACCESS`
/// (`processor:closing.costMapping:VIEW` / `RUN`); the bricks of «Закриття» give it.
pub const MAPPING_PROCESSOR: &str = "closing.costMapping";
pub use scheme::{
    CostScheme, NEW_ORGANIZATION_SCHEME, class8_transit, cost_scheme, set_scheme, transit_of,
};

use crate::app::CoreBuilder;
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::gl::GlEntry;
use crate::platform::ledger::accounts::Chart;
use crate::platform::ledger::transform::{EntryTransformExt, EntryWrite};
use crate::typed::TypedRow;

/// The subconto kinds an entry on class 8 keeps (`expense_item`, `division`).
pub const CLASS8_KINDS: [&str; 2] = ["expense_item", "division"];

/// The technical account that the class 8 write-off goes through (the expert: «проводки потрібно
/// робити не напряму, а через 899»; [`scheme::DEFAULT_TRANSIT`]): Дт 899 Кт 80–84, Дт 23 / 91–94 Кт
/// 899. Its balance after the closing is zero (the rule `engine.class8_closed`).
pub const TRANSIT_ACCOUNT: &str = crate::acc::ELEMENT_COSTS_TRANSIT_ACCOUNT.code();

/// Registers the option of the policy, the table of the mapping and the transformation of the
/// write path.
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    scheme::register(app);
    app.register(mapping::info_register());
    app.menu(crate::app::Menu::processor(mapping_processor()));
    app.app().entry_transform(transform);
}

/// The processor «Відповідність витрат класу 8» of the section «Закриття» (group «Довідники»):
/// the page of the dated rows of the table (`/closing/cost-mapping`).
pub fn mapping_processor() -> crate::platform::meta::sections::ProcessorMeta {
    crate::accounting::sections::standard_processor(
        MAPPING_PROCESSOR,
        "Відповідність витрат класу 8",
        "closing",
        10,
    )
    .group("catalogs")
    .route("/closing/cost-mapping")
    .method("costs.mapping.list")
    .hint("Куди закриття місяця списує витрати класу 8: стаття, підрозділ, рахунок з дати")
    // The costs of class 8 are kept by a legal entity (Закон № 996-XIV ст. 2;
    // Інструкція № 291)
    .visible(crate::platform::meta::sections::Visibility::legal_entity())
}

/// The value of a subconto kind on one side of an entry (`None` if the account has no such kind or
/// the value is empty).
pub fn sub_of(
    chart: &Chart,
    account: &str,
    sub: &[Option<String>; 3],
    kind: &str,
) -> Option<String> {
    chart
        .get(account)
        .and_then(|a| a.subconto_index(kind))
        .and_then(|i| sub.get(i).cloned().flatten())
}

/// The description text of a class 8 write-off entry.
pub fn writeoff_content(account: &str, target: &str) -> String {
    format!("Списання витрат за елементами (рахунок {account}) на рахунок {target}")
}

/// One side-swapping entry «Дт `dr` Кт `cr`» of `amount`; a negative amount reverses the sides.
fn signed_entry(
    dr: (&str, [Option<String>; 3]),
    cr: (&str, [Option<String>; 3]),
    amount: kernel::Amount,
    content: String,
) -> GlEntry {
    let (dr, cr, amount) = if amount.is_negative() {
        (cr, dr, -amount)
    } else {
        (dr, cr, amount)
    };
    let mut e = GlEntry::between(
        crate::typed::Account::stored(dr.0),
        crate::typed::Account::stored(cr.0),
        amount,
    );
    e.dr_sub = dr.1;
    e.cr_sub = cr.1;
    e.content(content)
}

/// The entries that write `amount` of the class 8 account `account` (`sub`) off to the function
/// account `target` (`target_sub`); a negative amount (more credits than debits) swaps the sides.
/// With `transit` ([`class8_transit`]), the write-off goes through the technical account
/// [`TRANSIT_ACCOUNT`] with the expense item and division of the class 8 side: Дт 899 Кт 80–84 and
/// Дт 23 / 91–94 Кт 899. Otherwise it is direct, Дт 23 / 91–94 Кт 80–84 (also when the chart has no
/// 899). This is the only builder of the write-off, for the closing step «Списання рахунків класу
/// 8» and for the entries of a closing step's expense. Writing off in the document itself (the BAS
/// variant) would therefore be a policy variant that calls it from [`transform`] for every writer.
pub fn writeoff_entries(
    chart: &Chart,
    account: &str,
    sub: &[Option<String>; 3],
    target: &str,
    target_sub: [Option<String>; 3],
    amount: kernel::Amount,
    transit: bool,
) -> Vec<GlEntry> {
    if !transit || chart.get(TRANSIT_ACCOUNT).is_none() {
        return vec![signed_entry(
            (target, target_sub),
            (account, sub.clone()),
            amount,
            writeoff_content(account, target),
        )];
    }
    let values: Vec<(&str, String)> = CLASS8_KINDS
        .iter()
        .filter_map(|k| sub_of(chart, account, sub, k).map(|v| (*k, v)))
        .collect();
    let transit_sub = crate::analytics::resolve::slots_of(chart, TRANSIT_ACCOUNT, &values);
    vec![
        signed_entry(
            (TRANSIT_ACCOUNT, transit_sub.clone()),
            (account, sub.clone()),
            amount,
            format!(
                "Списання витрат за елементами (рахунок {account}) на технічний рахунок {TRANSIT_ACCOUNT}"
            ),
        ),
        signed_entry(
            (target, target_sub),
            (TRANSIT_ACCOUNT, transit_sub),
            amount,
            format!(
                "Списання витрат за елементами (рахунок {account}) з технічного рахунку {TRANSIT_ACCOUNT} на рахунок {target}"
            ),
        ),
    ]
}

/// The element named by the expense item of an entry side (`costElement`, a class 8 account).
fn item_element(ctx: &ReadCtx<'_>, item: Option<&str>) -> Result<Option<String>> {
    // A subconto that is not an id means a damaged database, reported with its analytics.
    let Some(id) = crate::document::stored_subconto(ctx.app(), "expense_item", None, item)? else {
        return Ok(None);
    };
    let Some(item) = ctx.catalog_item_opt(&id)? else {
        return Ok(None);
    };
    Ok(item
        .data
        .read(crate::core_catalogs::ExpenseItemData::F.cost_element)?
        .map(|a| a.code().trim().to_string())
        .filter(|s| !s.is_empty()))
}

/// The write path transformation (see the module doc). `None` means the entry is written as the
/// writer built it: it is not an expense by element, the scheme has no class 8, or it is a stored
/// entry written again (it already carries its origin).
fn transform(ctx: &ReadCtx<'_>, w: &EntryWrite<'_>, e: &GlEntry) -> Result<Option<Vec<GlEntry>>> {
    if e.origin.is_some() || !is_expense_by_element(&e.dr, &e.cr) {
        return Ok(None);
    }
    // saturate: an entry without its own moment takes the moment of its recorder
    let date = e.moment.map_or(w.recorder.moment.date, |m| m.date);
    if !cost_scheme(ctx, &w.recorder.org, date)?.keeps_class8() {
        return Ok(None);
    }
    let chart = w.chart;
    let item = sub_of(chart, &e.dr, &e.dr_sub, "expense_item");
    let division = sub_of(chart, &e.dr, &e.dr_sub, "division");
    let element = item_element(ctx, item.as_deref())?;
    let account = class8_account_with(chart, &e.dr, &e.cr, element.as_deref(), e.element_hint());
    let values: Vec<(&str, String)> = [("expense_item", item), ("division", division)]
        .into_iter()
        .filter_map(|(k, v)| v.map(|v| (k, v)))
        .collect();
    let mut by_element = e.clone();
    by_element.dr_sub = crate::analytics::resolve::slots_of(chart, account.code(), &values);
    by_element.dr = account.into_account();
    by_element.dr_qty = None;
    by_element.dr_cur = None;
    by_element = by_element.origin(&e.dr, e.dr_sub.clone());
    // The cost object and the analytics set of the function account move with it: 80x carries them
    // in transit, never on its own side.
    if let Some(origin) = by_element.origin.as_mut() {
        origin.carrier = e.dr_carrier;
        origin.dims = e.dr_dims;
    }
    by_element.dr_carrier = None;
    by_element.dr_dims = None;
    let transit = class8_transit(ctx, &w.recorder.org, date)?;
    if !w.closing_step {
        return Ok(Some(vec![by_element]));
    }
    // A closing step writes into the month being closed, so the write-off follows immediately, with
    // the same line (Дт 831 Кт 131, Дт 899 Кт 831, Дт 92 Кт 899; without the transit Дт 92 Кт 831).
    let mut out = vec![by_element.clone()];
    for off in writeoff_entries(
        chart,
        &by_element.dr,
        &by_element.dr_sub,
        &e.dr,
        e.dr_sub.clone(),
        e.amount,
        transit,
    ) {
        let mut off = off.line(e.line_no);
        off.moment = e.moment;
        off.source = e.source.clone();
        // The write-off back to the function account brings its cost object and set back.
        if off.dr == e.dr {
            off.dr_carrier = e.dr_carrier;
            off.dr_dims = e.dr_dims;
        }
        if off.cr == e.dr {
            off.cr_carrier = e.dr_carrier;
            off.cr_dims = e.dr_dims;
        }
        out.push(off);
    }
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use crate::prelude::*;
    use crate::testing::TestApp;

    /// Parameters for closing January 2026 of `org`.
    fn january(org: Id) -> Value {
        json!({"org": org, "period": "2026-01"})
    }

    fn class8_and_9(t: &mut TestApp, org: Id) {
        let mut p = AccountingPolicy::default();
        super::set_scheme(&mut p, super::CostScheme::Class8And9).unwrap();
        t.set_policy(org, "2026-01-01", &p);
    }

    /// The write path: a document's «Дт 92 Кт 685» is written as «Дт 84 Кт 685» with 92 as the
    /// origin; an organization with the scheme «лише клас 9» writes it unchanged; the closing
    /// writes 84 off to 92 (and closes 92 to 791).
    #[test]
    fn the_write_path_and_the_writeoff() {
        let mut t = TestApp::builder()
            .today(kernel::parse_date("2026-02-20").unwrap())
            .build();
        let (org, other) = (t.org("ТОВ «8 і 9»"), t.org("ТОВ «Лише 9»"));
        class8_and_9(&mut t, org);
        let doc = t.manual(org, "2026-01-15", &[("92", "685", "1000")]);
        let e = t.entries(doc);
        assert_eq!(
            (e[0].entry.dr.as_str(), e[0].entry.cr.as_str()),
            ("84", "685")
        );
        assert_eq!(
            e[0].entry.origin.as_ref().map(|o| o.account.as_str()),
            Some("92")
        );
        let plain = t.manual(other, "2026-01-15", &[("92", "685", "1000")]);
        assert_eq!(t.entries(plain)[0].entry.dr, "92");
        assert_eq!(t.net(org, "84", "2026-01-31"), Amount::from_int(1000));
        assert_eq!(t.net(org, "92", "2026-01-31"), Amount::ZERO);
        let r = t.close_month(january(org));
        assert_eq!(r["closed"], true, "{r:#}");
        assert_eq!(t.net(org, "84", "2026-01-31"), Amount::ZERO);
        assert_eq!(t.net(org, "92", "2026-01-31"), Amount::ZERO);
        let step = r["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["code"] == "class8_writeoff")
            .unwrap();
        // Through the technical account 899.
        assert_eq!(step["entries"][0]["dr"], "899", "{step:#}");
        assert_eq!(step["entries"][0]["cr"], "84", "{step:#}");
        assert_eq!(step["entries"][1]["dr"], "92", "{step:#}");
        assert_eq!(step["entries"][1]["cr"], "899", "{step:#}");
        assert_eq!(t.net(org, "899", "2026-01-31"), Amount::ZERO);
    }

    /// The policy without the transit (`costs.class8Transit: false`) writes class 8 off
    /// directly: Дт 92 Кт 84.
    #[test]
    fn the_direct_writeoff_by_the_policy() {
        let mut t = TestApp::builder()
            .today(kernel::parse_date("2026-02-20").unwrap())
            .build();
        let org = t.org("ТОВ «Напряму»");
        let mut p = AccountingPolicy::default();
        let mut options = p.section::<super::scheme::CostOptions>().unwrap();
        options.scheme = super::CostScheme::Class8And9;
        options.class8_transit = false;
        p.set_section(&options);
        t.set_policy(org, "2026-01-01", &p);
        t.manual(org, "2026-01-15", &[("92", "685", "1000")]);
        let r = t.close_month(january(org));
        assert_eq!(r["closed"], true, "{r:#}");
        let step = r["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["code"] == "class8_writeoff")
            .unwrap();
        assert_eq!(step["entries"][0]["dr"], "92", "{step:#}");
        assert_eq!(step["entries"][0]["cr"], "84", "{step:#}");
        assert_eq!(t.net(org, "84", "2026-01-31"), Amount::ZERO);
    }
}
