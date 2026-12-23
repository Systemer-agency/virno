//! `diia-regime`: the question «is the organization a Дія Сіті resident on a date, and how is its
//! profit taxed» has one answer, `ctx.tax_regime(org, date)`
//! (`engine/src/accounting/tax_profile/regime.rs`). Otherwise the closing, the finances, the fixed
//! assets and the payroll would each read the raw status record and decide on their own, and the
//! copies would drift apart (as on the quarter after the status is lost). This check finds a new
//! copy.
//!
//! **A copy** is a function (outside `#[cfg(test)]` and outside
//! `engine/src/accounting/tax_profile/`, in `mod-*`, the engine and the platform) that both
//!
//! * reads the raw status record: a call `diia_city_status(…)` / `diia_city_history(…)` or the code
//!   of its information register `"diia_city_status"`, and
//! * decides by the record's fields: `.resident` in a condition (followed by `&&`, `||`, `)` or the
//!   `{` of an `if`, or after `!`), `.profit_regime` compared (`==`, `!=`, `match`), or
//!   `.status_date` compared with a date (`<`, `>`, `<=`, `>=`) or filtered (`.filter(…)`).
//!
//! A call to `is_diia_city_resident(…)`, a removed reader, is a copy by itself.
//!
//! **Not copies:** `ctx.tax_regime(..)` and its methods; reading the history only for its dates
//! (`for (from, _) in ctx.diia_city_history(org)?`, where a field is kept as a candidate date and
//! `tax_regime` gives the answer: `mod-assets/src/queries/special_conditions.rs`); the raw record
//! returned or serialized as is (`org.diiaCityStatus.get` / `.list`: `"resident": s.resident`, a
//! struct field `resident: …`); the setup wizard, which decides by the `ProfitRegime` of the status
//! the accountant enters, not of a stored record (no raw read).
//!
//! Key: file, count of functions with a copy.

use crate::lexer::{Tok, Token, skip_group};
use crate::ratchet::{Findings, count};
use crate::workspace::{Input, is_core_scanned};

/// The environment variable that lets `--write-allowlists` add a key or raise a count (its value
/// says why); otherwise the rewrite only lowers the list.
pub const GROWTH_ENV: &str = "DIIA_REGIME_ALLOW_GROWTH";

/// The single source of the answer: files under it are the implementation.
pub const SOURCE: &str = "engine/crates/engine/src/accounting/tax_profile/";

fn punct(toks: &[Token], i: usize, c: char) -> bool {
    toks.get(i).is_some_and(|t| t.is_punct(c))
}

/// `toks[i]` is `.` followed by the identifier `field` that is not called (`.field(`).
fn field_at(toks: &[Token], i: usize, field: &str) -> bool {
    punct(toks, i, '.')
        && toks.get(i + 1).is_some_and(|t| t.is_ident(field))
        && !punct(toks, i + 2, '(')
}

/// A comparison operator `==` / `!=` starting at `toks[i]`.
fn eq_at(toks: &[Token], i: usize) -> bool {
    (punct(toks, i, '=') || punct(toks, i, '!')) && punct(toks, i + 1, '=')
}

/// An ordering operator `<`, `>`, `<=`, `>=` at `toks[i]` (not `->`, `=>`, `<<`).
fn order_at(toks: &[Token], i: usize) -> bool {
    let lt_gt = punct(toks, i, '<') || punct(toks, i, '>');
    lt_gt
        && !(i > 0 && (punct(toks, i - 1, '-') || punct(toks, i - 1, '=')))
        && !punct(toks, i + 1, '<')
        && !punct(toks, i + 1, '>')
}

/// The function reads the raw record of the status.
fn reads_raw(toks: &[Token]) -> bool {
    toks.iter().enumerate().any(|(i, t)| match &t.tok {
        Tok::Ident(w) => {
            (w == "diia_city_status" || w == "diia_city_history") && punct(toks, i + 1, '(')
        }
        Tok::Str(s) => s == "diia_city_status",
        Tok::Punct(_) | Tok::Num(_) | Tok::Other => false,
    })
}

/// The function decides by a field of the record (see the module comment).
fn decides(toks: &[Token]) -> bool {
    (0..toks.len()).any(|i| {
        if field_at(toks, i, "resident") {
            let after = i + 2;
            let in_condition = (punct(toks, after, '&') && punct(toks, after + 1, '&'))
                || (punct(toks, after, '|') && punct(toks, after + 1, '|'))
                || punct(toks, after, ')')
                || punct(toks, after, '{');
            // `!status.resident`, `x && s.resident`: the receiver right before the dot
            let before = i.checked_sub(2);
            let negated = before.is_some_and(|b| {
                punct(toks, b, '!')
                    || (b >= 1 && punct(toks, b, '&') && punct(toks, b - 1, '&'))
                    || (b >= 1 && punct(toks, b, '|') && punct(toks, b - 1, '|'))
            });
            return in_condition || negated;
        }
        if field_at(toks, i, "profit_regime") {
            let compared = eq_at(toks, i + 2) || (i >= 3 && eq_at(toks, i - 3));
            // `match status.profit_regime {`
            let matched = i >= 2 && toks[i - 2].is_ident("match");
            return compared || matched;
        }
        if field_at(toks, i, "status_date") {
            let filtered = field_like_call(toks, i + 2, "filter");
            let ordered = order_at(toks, i + 2)
                || (i >= 2 && order_at(toks, i - 2))
                || (i >= 3 && punct(toks, i - 2, '=') && order_at(toks, i - 3));
            return filtered || ordered;
        }
        false
    })
}

/// `toks[i]` starts `.name(`.
fn field_like_call(toks: &[Token], i: usize, name: &str) -> bool {
    punct(toks, i, '.')
        && toks.get(i + 1).is_some_and(|t| t.is_ident(name))
        && punct(toks, i + 2, '(')
}

/// The functions of a token list: `(line of fn, tokens from `fn` to the end of the body)`.
/// A nested function is part of the one that holds it.
fn functions(toks: &[Token]) -> Vec<(u32, &[Token])> {
    let mut out = Vec::new();
    let mut k = 0;
    while k < toks.len() {
        if !(toks[k].is_ident("fn") && toks.get(k + 1).is_some_and(|t| t.ident().is_some())) {
            k += 1;
            continue;
        }
        let mut j = k + 2;
        let mut body = None;
        while j < toks.len() {
            match toks[j].tok {
                Tok::Punct('(' | '[') => j = skip_group(toks, j),
                Tok::Punct('{') => {
                    body = Some(j);
                    break;
                }
                Tok::Punct(';') => break,
                _ => j += 1,
            }
        }
        match body {
            Some(open) => {
                let end = skip_group(toks, open);
                out.push((toks[k].line, &toks[k..end]));
                k = end;
            }
            None => k = j + 1,
        }
    }
    out
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for (krate, units) in &input.sources {
        if !is_core_scanned(krate) {
            continue;
        }
        for u in units {
            if u.path.starts_with(SOURCE) {
                continue;
            }
            for (line, f) in functions(&u.code) {
                let revived = f
                    .iter()
                    .enumerate()
                    .any(|(i, t)| t.is_ident("is_diia_city_resident") && punct(f, i + 1, '('));
                if revived || (reads_raw(f) && decides(f)) {
                    count(&mut out, u.path.clone(), format!("{}:{line}", u.path));
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake::{input, krate};

    fn found(files: &[(&str, &str, &str)]) -> Vec<String> {
        let crates = files.iter().map(|(c, _, _)| krate(c)).collect();
        let f = run(&input(crates, files)).unwrap();
        f.iter()
            .map(|(k, v)| format!("{k} {}", v.count.unwrap_or(0)))
            .collect()
    }

    /// The check finds copies of the forms that `ctx.tax_regime` replaces.
    #[test]
    fn the_old_copies_are_found() {
        // closing: queries/capital_tax.rs
        let c1 = "fn special_record(ctx: &ReadCtx<'_>, org: &Id, date: NaiveDate) -> Result<bool> {
            Ok(ctx.is_diia_city_resident(org, date)?
                && ctx
                    .diia_city_status(org, date)?
                    .is_some_and(|(_, s)| s.profit_regime == ProfitRegime::Special))
        }
        pub fn is_special(ctx: &ReadCtx<'_>, org: &Id, date: NaiveDate) -> Result<bool> {
            if special_record(ctx, org, date)? { return Ok(true); }
            let Some((from, status)) = ctx.diia_city_status(org, date)? else { return Ok(false); };
            if status.resident { return Ok(false); }
            let Some(before) = from.pred_opt() else { return Ok(false); };
            Ok(date < after_quarter_of(from) && special_record(ctx, org, before)?)
        }";
        // fixed assets: validate.rs
        let a1 = "pub fn min_term_shortfall(ctx: &dyn PostingReads, org: &Id, on: Date) -> Result<bool> {
            Ok(group.min_years() > 0
                && ctx
                    .diia_city_status(org, on)?
                    .is_some_and(|(_, s)| s.resident && s.profit_regime == ProfitRegime::Special))
        }";
        // payroll: diia/mod.rs and diia/annual.rs
        let p1 = "pub fn month_regime(ctx: &dyn PostingReads, org: &Id, p: Period) -> Result<Option<DiiaMonth>> {
            let Some((_, status)) = ctx.diia_city_status(org, p.last_day())? else {
                return Ok(None);
            };
            let Some(status_date) = status
                .status_date
                .filter(|d| status.resident && *d <= p.last_day())
            else {
                return Ok(None);
            };
            Ok(Some(DiiaMonth::new(status_date)))
        }";
        let p2 = "fn compliance(ctx: &ReadCtx<'_>, org: &Id, year: i32) -> Result<()> {
            let Some(status_date) = ctx
                .diia_city_status(org, year_end)?
                .and_then(|(_, s)| s.status_date.filter(|_| s.resident))
            else { return Ok(()); };
            Ok(())
        }";
        // A raw read of the information register by its code.
        let raw = r#"fn on(ctx: &ReadCtx<'_>, org: &Id, d: Date) -> Result<bool> {
            let rec = ctx.slice_last("diia_city_status", d, &[("org", org)])?;
            Ok(rec.is_some_and(|r| r.get_bool("resident") && !r.resident))
        }"#;
        // the removed reader, revived
        let revived = "fn f(ctx: &ReadCtx<'_>, org: &Id, d: Date) -> Result<bool> { \
                       ctx.is_diia_city_resident(org, d) }";
        assert_eq!(
            found(&[
                ("mod-closing", "queries/capital_tax.rs", c1),
                ("mod-assets", "model/validate.rs", a1),
                ("mod-payroll", "payroll/queries/diia/mod.rs", p1),
                ("mod-payroll", "payroll/queries/diia/annual.rs", p2),
                ("engine", "accounting/x.rs", raw),
                ("engine", "accounting/y.rs", revived),
            ]),
            vec![
                "engine/crates/engine/src/accounting/x.rs 1",
                "engine/crates/engine/src/accounting/y.rs 1",
                "modules/assets/backend/src/model/validate.rs 1",
                "modules/closing/backend/src/queries/capital_tax.rs 2",
                "modules/payroll/backend/src/payroll/queries/diia/annual.rs 1",
                "modules/payroll/backend/src/payroll/queries/diia/mod.rs 1",
            ]
        );
    }

    #[test]
    fn the_one_source_and_its_honest_readers_are_not_copies() {
        // the new API
        let regime = "pub fn special_on(ctx: &ReadCtx<'_>, org: &Id, date: Date) -> Result<bool> {
            Ok(ctx.tax_regime(org, date)?.special_resident())
        }
        fn month(ctx: &dyn PostingReads, org: &Id, p: Period) -> Result<Option<Date>> {
            Ok(ctx.tax_regime(org, p.last_day())?.diia_city.map(|s| s.since))
        }";
        // The history for its dates only, the answer from tax_regime.
        let dates = "fn spans(ctx: &dyn PostingReads, org: &Id) -> Result<Vec<(Date, bool)>> {
            let mut dates = BTreeSet::new();
            for (from, status) in ctx.diia_city_history(org)? {
                dates.insert(from);
                if let Some(d) = status.status_date { dates.insert(d); }
            }
            let mut out = Vec::new();
            for d in dates { out.push((d, ctx.tax_regime(org, d)?.special_conditions())); }
            Ok(out)
        }
        pub fn special_since(ctx: &ReadCtx<'_>, org: &Id, date: Date) -> Result<Option<Date>> {
            let history: Vec<Date> = ctx.diia_city_history(org)?.into_iter()
                .map(|(from, _)| from).filter(|from| *from <= date).collect();
            Ok(history.first().copied())
        }";
        // The use cases that return the raw record as it is.
        let usecases = r#"fn execute(&self, input: In, ctx: &ReadCtx<'_>) -> Result<Rec> {
            let (from, status) = ctx.diia_city_status(&input.org, date)?.unwrap_or_default();
            let mut v = json!({"resident": status.resident, "statusDate": status.status_date});
            v["isResident"] = json!(ctx.tax_regime(&input.org, date)?.is_resident());
            Ok(Rec { resident: status.resident, from })
        }"#;
        // The setup wizard: the status the accountant enters, no stored record.
        let wizard =
            "fn apply(ctx: &mut WriteCtx<'_>, org: &Id, status: &DiiaCityStatus) -> Result<()> {
            let from = status.status_date.ok_or_else(|| Error::field(\"x\", \"y\"))?;
            if status.profit_regime == crate::diia_city::ProfitRegime::Special && status.resident {
                ctx.set_diia_city_status(org, from, status)?;
            }
            Ok(())
        }";
        // The implementation itself, and test code.
        let source =
            "pub fn tax_regime(ctx: &dyn PostingReads, org: &Id, d: Date) -> Result<TaxRegime> {
            let h = ctx.diia_city_history(org)?;
            Ok(regime_on(&h, d, |s| s.resident && s.profit_regime == ProfitRegime::Special))
        }";
        let test = "#[cfg(test)] mod tests { fn f(ctx: &ReadCtx<'_>) { \
                    ctx.diia_city_status(org, d).unwrap().unwrap().1.resident && true; } }";
        assert!(
            found(&[
                ("mod-finance", "queries/dividends.rs", regime),
                ("mod-assets", "queries/special_conditions.rs", dates),
                ("engine", "accounting/usecases/diia_city/get.rs", usecases),
                ("engine", "accounting/setup/steps.rs", wizard),
                ("engine", "accounting/tax_profile/regime.rs", source),
                ("mod-payroll", "payroll/queries/diia/mod.rs", test),
            ])
            .is_empty()
        );
    }

    #[test]
    fn crates_outside_the_modules_and_the_core_are_not_scanned() {
        let a1 =
            "fn f(ctx: &X) -> bool { ctx.diia_city_status(o, d).is_some_and(|(_, s)| s.resident) }";
        assert!(found(&[("golden-tests", "lib.rs", a1)]).is_empty());
        assert_eq!(
            found(&[("mod-x", "lib.rs", a1)]),
            vec!["modules/x/backend/src/lib.rs 1"]
        );
    }
}
