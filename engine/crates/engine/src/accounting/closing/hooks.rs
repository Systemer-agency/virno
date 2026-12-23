//! What a module adds to the core closing (service `closing`). The core knows nothing about
//! modules: a module contributes to the extension points below in its `Module::register`.
//!
//! * extension point [`ClosingInputs`]: a module table that is an input of a month closing
//!   ([`ClosingInput`]: `code`, `feed`). [`super::fingerprint`] feeds its rows after the ledger
//!   inputs, in the order of the codes, so a change to the table marks a closed month «потребує
//!   перезакриття» (mod-localtax: what the step would accrue; mod-closing: the opening tax losses
//!   and the previous year's income, which decide the profit tax);
//! * extension point [`ClosingSnapshots`]: module figures stored with a closed month under their
//!   code and compared by the re-closing impact report (`closing.impact.start`, [`super::impact`];
//!   [`ClosingSnapshot`]: `code`, `take`, `compare`); mod-vat keeps the month's VAT declaration
//!   (`vat`);
//! * extension point [`YearCloseChecks`]: checks that `closing.year.close` runs after the months of
//!   the year are closed ([`YearCloseCheck`]: `check`; mod-statements: the control relations of the
//!   financial statements, НП(С)БО 1);
//! * port [`BalanceSheetTotals`] (`m.contribute::<dyn BalanceSheetTotals>(…)`): the balance sheet
//!   totals that the step `final_checks` compares (assets = equity and liabilities). Without a
//!   provider the step checks only the accounts.
//!
//! * port [`FiledStatements`] (`m.contribute::<dyn FiledStatements>(…)`): the years whose annual
//!   financial statements are filed; reopening a month of such a year, or moving the lock date into
//!   it, requires a reason ([`super::filed_year`]). Without a provider no year counts as filed.
//!
//! The three extension points are `Many`, each with its own trait and no optional method: a
//! contribution to a point provides everything the point needs (an input without its place in the
//! fingerprint does not compile), so the core cannot miss a part a module forgot to switch on. The
//! core reads them through [`ClosingHooks`]: the inputs in the order of their codes, the snapshots
//! and the year checks in the order of the contributions. A code is unique within its point (D02).

use chrono::NaiveDate;
use kernel::{Amount, Id, Period};
use serde_json::Value;

use crate::app::{App, AppBuilder, Contribution, CoreBuilder, Many, Point};
use crate::error::Result;
use crate::platform::closing::{Diagnostic, Link};
use crate::posting::PostingReads;

/// A table of a module in the fingerprint of the closing (a contribution to [`ClosingInputs`]).
/// It reads only.
#[engine_macros::scoped]
pub trait ClosingInput: Send + Sync {
    /// The table's code among the fingerprint inputs (`closing.tax_losses`). It also sets the
    /// table's position: inputs are fed in the order of their codes (unique, D02), so the bytes of
    /// the fingerprint do not depend on the order of the modules (D12). Renaming an input changes
    /// the fingerprint of every closed month that includes it («потребує перезакриття»).
    fn code(&self) -> &str;

    /// Feeds the table's rows for the closing of `period` into the fingerprint (`sink` takes the
    /// bytes; [`crate::platform::queries::feed_own_rows`] writes the rows of a query in the format
    /// of the ledger inputs).
    fn feed(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        period: Period,
        sink: &mut dyn FnMut(&[u8]),
    ) -> Result<()>;
}

/// A module's figures in the snapshot of a closed month (a contribution to [`ClosingSnapshots`]).
/// It only reads: it gets a read context, not the closing's write context.
#[engine_macros::scoped]
pub trait ClosingSnapshot: Send + Sync {
    /// The key of these figures in the stored snapshot and in each month of the impact report.
    fn code(&self) -> &str;

    /// Takes the figures of a closed month; `None` if there is nothing to keep (e.g. no
    /// declaration).
    fn take(&self, ctx: &dyn PostingReads, org: &Id, period: Period) -> Result<Option<Value>>;

    /// Takes the month's figures again after its re-closing in the dry run of the impact report
    /// (`closing.impact.start`), given the baseline figures (`stored`: kept when the month was
    /// closed, or taken before the dry run). A figure that reflects not the month's books but the
    /// moment it is taken (the amount under п. 200¹.3 ПКУ «на момент подання» in line 19.1 of the
    /// VAT declaration, estimated on the filing day, Порядок № 21 розд. V п. 5) is kept from
    /// `stored`, so that the report shows only what the re-closing changes. Defaults to
    /// [`ClosingSnapshot::take`].
    fn retake(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        period: Period,
        stored: Option<&Value>,
    ) -> Result<Option<Value>> {
        let _ = stored;
        self.take(ctx, org, period)
    }

    /// Compares the figures stored when the month was closed with those after a re-closing and
    /// returns the changes for the impact report (`None` if there is nothing to compare).
    fn compare(&self, before: Option<&Value>, after: Option<&Value>) -> Option<Value>;
}

/// A year closing check (a contribution to [`YearCloseChecks`]). It only reads.
#[engine_macros::scoped]
pub trait YearCloseCheck: Send + Sync {
    /// Checks the year `from..=to` after its months are closed.
    fn check(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<Diagnostic>>;
}

/// The extension point for closing fingerprint inputs (`Many`).
pub struct ClosingInputs;

// surface: the point ClosingInputs — the extension point for closing fingerprint inputs (`Many`)
impl Point for ClosingInputs {
    type Item = dyn ClosingInput;
    type Arity = Many;
    const NAME: &'static str = "closing_inputs";

    fn verify(
        items: &[Contribution<Self::Item>],
        view: &crate::app::BuildView<'_>,
        out: &mut crate::platform::declare::Findings,
    ) {
        none_over_the_books(Self::NAME, items, view, out);
    }

    // The contributor runs on behalf of its own module (the guard of the module tables).
    fn scoped(
        item: std::sync::Arc<dyn ClosingInput>,
        scope: crate::platform::acting::ModuleScope,
    ) -> std::sync::Arc<dyn ClosingInput> {
        std::sync::Arc::new(scope.wrap(item))
    }
}

/// The extension point for module figures in the snapshot of a closed month (`Many`).
pub struct ClosingSnapshots;

// surface: the point ClosingSnapshots — the extension point for module figures in the snapshot of a
// closed month (`Many`)
impl Point for ClosingSnapshots {
    type Item = dyn ClosingSnapshot;
    type Arity = Many;
    const NAME: &'static str = "closing_snapshots";

    fn verify(
        items: &[Contribution<Self::Item>],
        view: &crate::app::BuildView<'_>,
        out: &mut crate::platform::declare::Findings,
    ) {
        none_over_the_books(Self::NAME, items, view, out);
    }

    // The contributor runs on behalf of its own module (the guard of the module tables).
    fn scoped(
        item: std::sync::Arc<dyn ClosingSnapshot>,
        scope: crate::platform::acting::ModuleScope,
    ) -> std::sync::Arc<dyn ClosingSnapshot> {
        std::sync::Arc::new(scope.wrap(item))
    }
}

/// The extension point for year closing checks (`Many`).
pub struct YearCloseChecks;

// surface: the point YearCloseChecks — the extension point for year closing checks (`Many`)
impl Point for YearCloseChecks {
    type Item = dyn YearCloseCheck;
    type Arity = Many;
    const NAME: &'static str = "year_close_checks";

    fn verify(
        items: &[Contribution<Self::Item>],
        view: &crate::app::BuildView<'_>,
        out: &mut crate::platform::declare::Findings,
    ) {
        none_over_the_books(Self::NAME, items, view, out);
    }

    // The contributor runs on behalf of its own module (the guard of the module tables).
    fn scoped(
        item: std::sync::Arc<dyn YearCloseCheck>,
        scope: crate::platform::acting::ModuleScope,
    ) -> std::sync::Arc<dyn YearCloseCheck> {
        std::sync::Arc::new(scope.wrap(item))
    }
}

/// The closing does not depend on over-ledger modules, so a contribution from a module of tier
/// [`crate::ModuleTier::Extension`] to a closing extension point (a fingerprint input, a snapshot
/// figure, a year check) is a build error. The platform enforces the rest of this second line of
/// defense (`platform::extension_module::findings`); these points belong to the closing, which the
/// platform layer does not know about.
fn none_over_the_books<T: ?Sized>(
    point: &str,
    items: &[Contribution<T>],
    view: &crate::app::BuildView<'_>,
    out: &mut crate::platform::declare::Findings,
) {
    for c in items {
        let module = c.module();
        let over = view
            .manifests()
            .iter()
            .any(|m| m.code == module.as_str() && m.tier == crate::ModuleTier::Extension);
        if over {
            out.add_in(
                crate::platform::declare::Check::D09,
                crate::platform::declare::Mode::Error,
                module,
                format!("point:{point}"),
                format!(
                    "модуль над обліком «{module}» вносить у закриття місяця (точка «{point}»): модуль над обліком не бере участі в закритті"
                ),
            );
        }
    }
}

impl<T: ClosingInput + 'static> crate::platform::app::Accepts<T> for ClosingInputs {
    fn item(value: T) -> std::sync::Arc<dyn ClosingInput> {
        std::sync::Arc::new(value)
    }
}

impl<T: ClosingSnapshot + 'static> crate::platform::app::Accepts<T> for ClosingSnapshots {
    fn item(value: T) -> std::sync::Arc<dyn ClosingSnapshot> {
        std::sync::Arc::new(value)
    }
}

impl<T: YearCloseCheck + 'static> crate::platform::app::Accepts<T> for YearCloseChecks {
    fn item(value: T) -> std::sync::Arc<dyn YearCloseCheck> {
        std::sync::Arc::new(value)
    }
}

/// Keys used by the core's own figures and by the impact month: no module snapshot may use them.
const RESERVED_SNAPSHOT_KEYS: [&str; 10] = [
    "trialBalance",
    "period",
    "label",
    "status",
    "baseline",
    "failed",
    "error",
    "diagnostics",
    "steps",
    "unchanged",
];

/// The application's fingerprint inputs in code order, resolved by `build` from the contributions
/// to [`ClosingInputs`] (an application slot).
#[derive(Default)]
struct InputOrder(Vec<Contribution<dyn ClosingInput>>);

/// How the core reads the hooks of the closing: the three points, each in its order.
pub struct ClosingHooks;

impl ClosingHooks {
    /// The fingerprint inputs in code order (none if no module contributes one).
    pub fn inputs(app: &App) -> &[Contribution<dyn ClosingInput>] {
        // saturate: an application without the order of inputs has none
        app.slot::<InputOrder>().map_or(&[], |o| o.0.as_slice())
    }

    /// The snapshot figures of a closed month, in contribution order (a declared list, D12: the
    /// keys of a stored snapshot are a map).
    pub fn snapshots(app: &App) -> &[Contribution<dyn ClosingSnapshot>] {
        app.contributions::<ClosingSnapshots>()
    }

    /// The year closing checks, in contribution order (a declared list, D12).
    pub fn year_checks(app: &App) -> &[Contribution<dyn YearCloseCheck>] {
        app.contributions::<YearCloseChecks>()
    }
}

/// A `build` step (registered by the core): orders the inputs contributed to [`ClosingInputs`] by
/// their codes. An input or snapshot code given twice, or a snapshot under a core key, is a D02
/// error. The step does not add to the `build` errors it receives (every `build` step has the same
/// signature).
pub(crate) fn resolve(app: &mut AppBuilder, _errors: &mut Vec<String>) {
    // A code given twice, or a snapshot under a core key, is D02; of duplicates, the first stays.
    let mut twice: Vec<(String, String, String)> = Vec::new();
    let mut inputs: Vec<Contribution<dyn ClosingInput>> = Vec::new();
    for c in app.contributed::<ClosingInputs>() {
        let module = c.module().as_str().to_string();
        let code = c.item().code();
        if let Some(first) = inputs.iter().find(|i| i.item().code() == code) {
            twice.push((
                module.clone(),
                format!("closing_input:{code}"),
                format!(
                    "вхід відбитка закриття «{code}» оголошено двічі: модулями «{}» і «{module}»",
                    first.module().as_str()
                ),
            ));
            continue;
        }
        inputs.push(c.clone());
    }
    inputs.sort_by(|a, b| a.item().code().cmp(b.item().code()));
    let mut snapshots: Vec<(String, String)> = Vec::new();
    for c in app.contributed::<ClosingSnapshots>() {
        let module = c.module().as_str().to_string();
        let code = c.item().code();
        if RESERVED_SNAPSHOT_KEYS.contains(&code) {
            twice.push((
                module.clone(),
                format!("closing_snapshot:{code}"),
                format!("знімок закриття «{code}» займає ключ ядра"),
            ));
        } else if let Some((_, first)) = snapshots.iter().find(|(c, _)| c == code) {
            twice.push((
                module.clone(),
                format!("closing_snapshot:{code}"),
                format!(
                    "знімок закриття «{code}» оголошено двічі: модулями «{first}» і «{module}»"
                ),
            ));
        } else {
            snapshots.push((code.to_string(), module));
        }
    }
    app.slot_mut::<InputOrder>().0 = inputs;
    for (module, subject, body) in twice {
        crate::platform::declare::push_as(
            app,
            crate::platform::declare::Check::D02,
            crate::platform::declare::Mode::Error,
            &module,
            subject,
            body,
        );
    }
}

/// The step of `build` that resolves the hooks (the core registers it with its points).
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.build_step(resolve);
}

/// The totals of the balance sheet on a date (form № 1 / 1-м of the financial statements).
#[derive(Debug, Clone, PartialEq)]
pub struct BalanceTotals {
    /// Line 1300 «Баланс» of the assets.
    pub assets: Amount,
    /// Line 1900 «Баланс» of the equity and liabilities.
    pub liabilities: Amount,
    /// The report that shows the balance sheet (linked from the mismatch diagnostic).
    pub report: Link,
}

/// The financial statements port used by the step `final_checks`: the balance sheet on the last day
/// of the month, built from the mapping of accounts to its lines (НП(С)БО 1; provided by
/// mod-statements).
#[engine_macros::scoped]
pub trait BalanceSheetTotals: Send + Sync {
    fn totals(&self, ctx: &dyn PostingReads, org: &Id, date: NaiveDate) -> Result<BalanceTotals>;
}

/// The port for filed financial statements (provided by mod-statements): the years for which an
/// organization's annual financial statements are marked as filed: «після подання річної фінансової
/// звітності програма вважає рік умовно закритим …; межа — подана річна фінансова звітність».
#[engine_macros::scoped]
pub trait FiledStatements: Send + Sync {
    fn filed_years(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
    ) -> Result<std::collections::BTreeSet<i32>>;
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::app::{Module, ModuleBuilder};
    use crate::platform::manifest::Manifest;

    #[repr(transparent)]
    struct Input(&'static str);

    impl ClosingInput for Input {
        fn code(&self) -> &str {
            self.0
        }
        fn feed(
            &self,
            _ctx: &dyn PostingReads,
            _org: &Id,
            _period: Period,
            _sink: &mut dyn FnMut(&[u8]),
        ) -> Result<()> {
            Ok(())
        }
    }

    struct Inputs(&'static str, &'static [&'static str]);

    impl Module for Inputs {
        fn manifest(&self) -> Manifest {
            Manifest::new(self.0, self.0)
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut ModuleBuilder<'_>) {
            for code in self.1 {
                m.contribute::<ClosingInputs>(Input(code));
            }
        }
    }

    fn codes(modules: &[&'static Inputs]) -> std::result::Result<Vec<String>, String> {
        let mut b = AppBuilder::new().platform(crate::EngineModule);
        for m in modules {
            b.add_module(*m);
        }
        let app = b.build().map_err(|e| e.to_string())?;
        Ok(ClosingHooks::inputs(&app)
            .iter()
            .map(|i| i.item().code().to_string())
            .collect())
    }

    static LOCAL: Inputs = Inputs("localtax", &["localtax.month"]);
    static CLOSING: Inputs = Inputs("closing", &["closing.tax_losses", "closing.prior_income"]);

    /// D12: the inputs of the fingerprint go by their codes, not by the order of
    /// the modules or of the contributions.
    #[test]
    fn the_inputs_of_the_fingerprint_go_by_their_codes() {
        let expected = [
            "closing.prior_income",
            "closing.tax_losses",
            "localtax.month",
        ];
        assert_eq!(codes(&[&LOCAL, &CLOSING]).unwrap(), expected);
        assert_eq!(codes(&[&CLOSING, &LOCAL]).unwrap(), expected);
    }
}
