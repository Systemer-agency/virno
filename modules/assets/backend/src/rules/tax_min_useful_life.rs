//! `assets.tax_min_useful_life` (Т4 `Bounded` + Т11 `NormPresent`): the tax useful life of an asset
//! put into use must not be shorter than the minimum of its tax group in force on the date of
//! commissioning, and that minimum must be defined on that date.
//!
//! **Basis.** ПКУ пп. 138.3.3 (мінімально допустимі строки корисного використання груп 2–9, 12–16),
//! п. 138.3.4 (нематеріальні активи груп 4, 5). The minimum is a dated norm of the law
//! (`assets.tax_min_term_<group>`, years, from 01.01.2011; an asset put into use before the lower
//! bound of the accounting takes the minimum of that bound: п. 6 підрозд. 4 розд. XX ПКУ,
//! `crate::model::catalogs::fixed_asset::min_term_on`). A later change of the minimum does not
//! revise the one chosen at commissioning.
//!
//! **What is checked.** Every recorder that puts an asset into use («Введення в експлуатацію»,
//! «Введення залишків необоротних активів»: the receipt of `assets.in_use`;
//! [`super::commissioned`]):
//! * Т4: the tax useful life of the card (months) ≥ 12 × the minimum of the group (years) on the
//!   date of commissioning. It does not check groups 10, 11 (100 % or 50/50), groups without a
//!   minimum or the tax production method from 23.05.2020 (пп. 138.3.3 абз. 1,
//!   `fixed_asset::min_term_exempt`);
//! * Т11: the minimum of a group that has one is defined on that date (a hole in the dated series
//!   of the parameter means the posting could not check the term).
//!
//! The documents reject such a commissioning themselves (1001 at the row): the rule guarantees the
//! books whatever writes them. It also finds a posted document whose minimum was entered later with
//! a date in the past (`integrity.start`; a repost then rejects it). The rule reads the card as it
//! is now, so it also finds a tax useful life shortened after commissioning (the card itself
//! rejects that: `fixed_asset::min_term_shortfall`). A resident of Дія Сіті on the special
//! conditions gets no exception: from the first day of the general conditions, the minimum applies
//! to the assets put into use on the special ones too (пп. 138.3.3 ПКУ).

use std::collections::BTreeMap;

use engine::invariants::templates::bounded::{Key, Scope};
use engine::invariants::{
    Absent, Aggregate, Bound, BoundBreach, Bounded, Demand, Demands, Factor, NormPresent, Presence,
};
use engine::prelude::*;
use engine::{Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome};
use engine::{RecorderData, RuleMeta};

use super::commissioned::commissioned;
use crate::documents::{COMMISSIONING, OPENING};
use crate::domain::term::Months;
use crate::model::catalogs::fixed_asset::{lawful_tax_life, min_term_exempt, min_term_version};
use crate::model::groups::{self, tax_group};
use crate::registers::REG_IN_USE;

/// Code of the rule.
pub const CODE: &str = "assets.tax_min_useful_life";

const NORM: &str = "ПКУ пп. 138.3.3 (мінімально допустимі строки амортизації груп основних засобів), п. 138.3.4 (нематеріальні активи)";

/// An asset of a recorder with a minimum term.
struct Term {
    /// [asset, group, date of commissioning].
    key: Key,
    /// The tax useful life of the card, months.
    life: Months,
    /// The minimum of the group on the date, in years (`None` if it is not defined).
    years: Option<u32>,
    /// The lawful term of пп. 138.3.3 when it is longer than the minimum (the accounting one),
    /// months: the bounds «= lawful» judge the asset instead of «≥ minimum».
    above_minimum: Option<Months>,
    /// The lawful term (the accounting one or the minimum), months: the bound «≤ lawful».
    lawful: Option<Months>,
}

/// The assets of a recorder with a minimum term.
fn terms(ctx: &ReadCtx<'_>, doc: &RecorderData) -> Result<Vec<Term>> {
    let mut out = Vec::new();
    for c in commissioned(ctx, doc)? {
        if c.card.tax_one_off()
            || !c.card.tax_group.has_min_term
            || min_term_exempt(ctx, &c.card, c.on)?
        {
            continue;
        }
        let key = vec![
            c.card.id.to_string(),
            c.card.tax_group.code.to_string(),
            c.on.to_string(),
        ];
        let years = min_term_version(ctx, c.card.tax_group, c.on)?;
        let lawful = match years {
            Some(_) => lawful_tax_life(ctx, &c.card, c.on)?,
            None => None,
        };
        out.push(Term {
            key,
            life: c.card.tax_life,
            years,
            above_minimum: lawful.filter(|l| l.months > l.minimum()).map(|l| l.months),
            lawful: lawful.map(|l| l.months),
        });
    }
    Ok(out)
}

fn document_of<'a>(scope: &'a Scope<'a>) -> Option<&'a RecorderData> {
    match scope {
        Scope::Document { doc } => Some(doc),
        Scope::Moment { .. } => None,
    }
}

/// The values of an aggregate of the bounds, by the key of the asset.
type Values = BTreeMap<Key, Decimal>;

/// The `pick` values (months or years) of the assets of the scope's document.
fn of_terms(
    ctx: &CheckCtx<'_>,
    scope: &Scope<'_>,
    pick: fn(&Term) -> Option<u32>,
) -> Result<Values> {
    let Some(doc) = document_of(scope) else {
        return Ok(BTreeMap::new());
    };
    Ok(terms(&ctx.read, doc)?
        .into_iter()
        .filter_map(|t| pick(&t).map(|v| (t.key, v.into())))
        .collect())
}

/// `A` of the bound «≥ minimum»: the tax useful life (months) of the assets that have a defined
/// minimum and whose lawful term is that minimum, or that have no lawful term (intangible assets).
fn tax_life(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<Values> {
    of_terms(ctx, scope, |t| {
        (t.years.is_some() && t.above_minimum.is_none()).then(|| t.life.get())
    })
}

/// `B`: the minimum of the group (years) on the date of commissioning.
fn min_years(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<Values> {
    of_terms(ctx, scope, |t| {
        t.years.filter(|_| t.above_minimum.is_none())
    })
}

/// `A` of the bound «≥ lawful»: the tax useful life of the assets whose lawful term is longer than
/// the minimum.
fn tax_life_above_minimum(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<Values> {
    of_terms(ctx, scope, |t| t.above_minimum.map(|_| t.life.get()))
}

/// `B` of the bound «≥ lawful»: that lawful term (months).
fn lawful_above_minimum(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<Values> {
    of_terms(ctx, scope, |t| t.above_minimum.map(Months::get))
}

/// `A` of the bound «≤ lawful»: the tax useful life of the assets with a lawful term.
fn tax_life_lawful(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<Values> {
    of_terms(ctx, scope, |t| t.lawful.map(|_| t.life.get()))
}

/// `B` of the bound «≤ lawful»: the lawful term (months).
fn lawful(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<Values> {
    of_terms(ctx, scope, |t| t.lawful.map(Months::get))
}

/// The parts of the key: the asset, the group, the date of commissioning.
fn parts<'a>(b: &'a BoundBreach<'_>) -> (&'a str, &'a str, Date) {
    // saturate: a part of the key that the breakdown does not have is blank
    let value = |i: usize| b.key.get(i).map_or("", |p| p.value.as_str());
    // saturate: a key without a date is the date of the check
    let on = kernel::parse_date(value(2)).unwrap_or(b.scope.date());
    (value(0), value(1), on)
}

fn breach_message(b: &BoundBreach<'_>) -> String {
    let (_, group, on) = parts(b);
    // saturate: a part of the key that the breakdown does not have is blank
    let name = b.key.first().map_or("", |p| p.name.as_str());
    // saturate: an unknown group shows as its code
    let label = tax_group(group).map_or(group, |g| g.label);
    // saturate: an unknown group cites the general norm of the minimum terms
    let norm = tax_group(group).map_or("пп. 138.3.3 ПКУ", groups::term_norm);
    if b.index > 0 {
        return format!(
            "«{name}»: податковий строк для групи «{label}» на дату введення в експлуатацію {} — {} міс., а не {} міс.: бухгалтерський строк, якщо він не менший за мінімальний строк групи, інакше — мінімальний ({norm})",
            kernel::format_date_ua(on),
            b.limit.decimal().normalize(),
            b.subject.decimal().normalize()
        );
    }
    format!(
        "«{name}»: мінімальний строк амортизації для групи «{label}» на дату введення в експлуатацію {} — {} р. ({} міс.); податковий строк {} міс. менший ({norm})",
        kernel::format_date_ua(on),
        b.base.decimal().normalize(),
        b.limit.decimal().normalize(),
        b.subject.decimal().normalize()
    )
}

fn breach_finding(f: Finding, b: &BoundBreach<'_>) -> Finding {
    let (asset, group, on) = parts(b);
    // Bound 0 is the minimum (years, months); bounds 1 and 2 are the lawful term of пп. 138.3.3
    // (months).
    let minimum = b.index == 0;
    f.key(json!({"asset": asset, "group": group, "date": on}))
        .field("assets")
        .details(json!({"asset": asset, "group": group, "commissionedOn": on,
            "taxUsefulLife": b.subject, "minYears": minimum.then_some(b.base),
            "minMonths": minimum.then_some(b.limit), "lawfulMonths": (!minimum).then_some(b.limit)}))
}

/// Т4: the tax useful life ≥ 12 × the minimum of the group. A fixed asset is also held to the
/// lawful term of пп. 138.3.3: not less than it when it is longer than the minimum, and never more
/// than it. Each wrong term gives one finding.
const TERM: Bounded = Bounded::per_document(CODE, "", NORM)
    .bounds(&[
        Bound::at_least(Aggregate::Custom(tax_life), Aggregate::Custom(min_years))
            // not-a-norm: technical: 12 months in a year (the minimum term from years to months);
            // the terms themselves are the norms assets.tax_min_term_<group>
            .times(Factor::Fixed(Decimal::from_parts(12, 0, 0, false, 0)))
            .named("податковий строк", "мінімальний строк групи"),
        Bound::at_least(
            Aggregate::Custom(tax_life_above_minimum),
            Aggregate::Custom(lawful_above_minimum),
        )
        .named("податковий строк", "строк за пп. 138.3.3 ПКУ"),
        Bound::at_most(Aggregate::Custom(tax_life_lawful), Aggregate::Custom(lawful))
            .named("податковий строк", "строк за пп. 138.3.3 ПКУ"),
    ])
    .message(breach_message)
    .cause("Податковий строк корисного використання не може бути меншим за мінімально допустимий строк податкової групи, чинний на дату введення в експлуатацію; для основного засобу він дорівнює бухгалтерському, якщо той не менший за мінімальний, інакше — мінімальному (пп. 138.3.3 ПКУ)")
    .fix("Відкрийте картку активу і запишіть її — податковий строк заповниться за нормою; потім перепроведіть документ")
    .finish(breach_finding);

/// The minimums a recorder needs: one per asset of a group with a minimum.
fn needs(ctx: &CheckCtx<'_>, doc: &RecorderData) -> Result<Vec<Demand>> {
    let mut out = Vec::new();
    for c in commissioned(&ctx.read, doc)? {
        let group = c.card.tax_group;
        if c.card.tax_one_off() || !group.has_min_term || min_term_exempt(&ctx.read, &c.card, c.on)?
        {
            continue;
        }
        out.push(
            Demand::new(groups::min_term_norm(group.code), c.on)
                .label(c.card.title())
                .key(json!({"asset": c.card.id, "group": group.code, "date": c.on, "param": true}))
                .details(json!({"asset": c.card.id, "group": group.code, "commissionedOn": c.on})),
        );
    }
    Ok(out)
}

/// The minimum of the group is defined on the date (for a date before the lower bound of the
/// accounting, on that bound: п. 6 підрозд. 4 розд. XX ПКУ).
fn defined(ctx: &ReadCtx<'_>, d: &Demand) -> Result<Option<String>> {
    // saturate: a detail without a group shows blank
    let group = d.details.get("group").and_then(Value::as_str).unwrap_or("");
    let Some(g) = tax_group(group) else {
        return Ok(None);
    };
    if !g.has_min_term {
        return Ok(None);
    }
    Ok(match min_term_version(ctx, g, d.at)? {
        Some(_) => None,
        None => Some(format!(
            "на дату введення в експлуатацію {} не задано мінімальний строк амортизації групи «{}» (норма законодавства «{}»): податковий строк не перевірено",
            kernel::format_date_ua(d.at),
            g.label,
            d.what
        )),
    })
}

fn absent_message(a: &Absent<'_>) -> String {
    format!("{}: {}", a.demand.label, a.why)
}

/// Т11: the minimum of the group is defined on the date of commissioning.
const MINIMUM_DEFINED: NormPresent = NormPresent::new(
    CODE,
    "",
    NORM,
    Demands::Document(needs),
    Presence::Custom(defined),
)
.message(absent_message)
.cause("Мінімальні строки податкових груп — норми законодавства з датою дії; на дату введення в експлуатацію значення немає")
.fix("Додайте версію норми на дату введення в експлуатацію в «Нормах законодавства»")
.field("assets");

/// See the module documentation.
pub struct TaxMinUsefulLife;

impl Invariant for TaxMinUsefulLife {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "Податковий строк корисного використання за пп. 138.3.3 ПКУ: не менший за мінімальний строк групи на дату введення в експлуатацію, для основного засобу — бухгалтерський або мінімальний"
    }

    fn norm(&self) -> &str {
        NORM
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Податковий кодекс України", "пп. 138.3.3"))
            .also(Basis::new("Податковий кодекс України", "п. 138.3.4"))
            .area("assets")
            .level(Level::L2)
            .gate(Gate::Commit)
            .outcome(Outcome::Business)
            .since("0.8.0")
            .cost(Cost::PerRecorder)
            .registers(&[REG_IN_USE])
            .legal_paths(&[COMMISSIONING, OPENING])
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        TERM.check_document(ctx, doc, out)?;
        MINIMUM_DEFINED.check_document(ctx, doc, out)
    }
}
