//! The rule templates Т4–Т12 (`engine/src/platform/integrity/templates/`), declared by a test
//! module over stub documents: what each template finds, its key and figures, the outcome the
//! registry gives it (a warning is a finding, a commit rule blocks with 1008 or 1001), a coverage
//! deadline, the gate of filing a form, and the dry run of a repost.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use chrono::NaiveDate;
use engine::invariants::templates::bounded::Scope;
use engine::invariants::templates::form_line::sum_of;
use engine::invariants::{
    Aggregate, Bound, Bounded, CheckCtx, Compare, CoverageByDeadline, Deadline, Demand, Demands,
    DocRecompute, DocTotalsMirror, Event, Factor, FormLine, FormSource, Gate, Lifecycle, LineCheck,
    NormPresent, Outcome, Permit, Presence, RateDate, RateOf, RateTimesBase, ReportFrom, Span,
    State, Term, Through, Tolerance, Total, Unkeyed,
};
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use engine::{Area, Basis, RecorderData, RuleMeta};
use pretty_assertions::assert_eq;

/// `test_note`: Дт 949 Кт 719 for the header amount.
fn note() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new("test_note", "Довідка", "Довідки", "test")
            .writes_entries()
            .field(FieldMeta::amount("amount", "Сума"))
            .field(
                FieldMeta::reference("of", "До документа", "test_note")
                    .link(engine::links::LinkKind::Mentions),
            ),
        |_ctx, doc| {
            let amount = doc.header.get_amount("amount")?;
            let mut set = MovementSet::new();
            set.entry(GlEntry::new("949", "719", amount));
            Ok(set)
        },
    )
    .checked()
}

/// A tax register: base and amount by kind.
const TAX: &str = "test_tax";

fn tax_register() -> RegisterDef {
    RegisterDef::turnover(TAX, "Тестовий податок")
        .dim("kind", "Вид", None)
        .resource("base", "База", ResourceKind::Amount)
        .resource("amount", "Сума", ResourceKind::Amount)
}

/// `test_tax_doc`: a [`TAX`] movement (`PDFO`) with the header's base and amount; the header
/// `total` is what the document shows, and `item` is the object it is about.
fn tax_doc() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new("test_tax_doc", "Нарахування", "Нарахування", "test")
            .moves(&[TAX])
            .field(FieldMeta::amount("base", "База"))
            .field(FieldMeta::amount("amount", "Сума"))
            .field(FieldMeta::amount("total", "Разом"))
            .field(FieldMeta::reference("item", "Об'єкт", "item")),
        |_ctx, doc| {
            let mut set = MovementSet::new();
            set.movement(
                RegMovement::receipt(TAX)
                    .dim("kind", "PDFO")
                    .amount("base", doc.header.get_amount("base")?)
                    .amount("amount", doc.header.get_amount("amount")?),
            );
            Ok(set)
        },
    )
    .checked()
}

fn org_with_policy(t: &mut TestApp) -> Id {
    let org = t.org("ТОВ «Тест»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    org
}

fn post(t: &mut TestApp, ty: &str, org: Id, date: &str, header: Value) -> Id {
    let doc = t.doc_json(ty, org, date, header, json!({}));
    let saved = t.save_doc(doc, true);
    Id::parse(saved["id"].as_str().unwrap()).unwrap()
}

fn post_err(
    t: &mut TestApp,
    ty: &str,
    org: Id,
    date: &str,
    header: Value,
) -> engine::testing::RpcError {
    let doc = t.doc_json(ty, org, date, header, json!({}));
    t.err("doc.save", json!({"doc": doc, "post": true}))
}

/// The findings of `rule` of `integrity.start` with these params.
fn findings_of(t: &mut TestApp, rule: &str, params: Value) -> Vec<Value> {
    let r = t.ok("integrity.start", params);
    r["findings"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(r["violations"].as_array().into_iter().flatten())
        .filter(|f| f["rule"] == rule || f["code"] == rule)
        .cloned()
        .collect()
}

fn warn(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::new("Тестова норма", "п. 1"))
        .gate(Gate::Integrity)
        .outcome(Outcome::Warn)
}

fn warn_at_commit(m: RuleMeta) -> RuleMeta {
    warn(m).gate(Gate::Commit)
}

fn bug(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::new("Тестова норма", "п. 1"))
        .gate(Gate::Commit)
        .outcome(Outcome::Bug)
}

fn business(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::new("Тестова норма", "п. 1"))
        .gate(Gate::Commit)
        .outcome(Outcome::Business)
}

// --- Т4 Bounded --------------------------------------------------------------------------------

/// Кт 719 ≤ k × Дт 949, where k is the parameter `test_k` on the date.
const HALF: Bounded = Bounded::state(
    "test.credit_within_half",
    "Тест: кредит 719 не більший за частку дебету 949",
    "Тестова норма, п. 1",
    engine::invariants::templates::bounded::area_end,
)
.bounds(&[
    Bound::at_most(Aggregate::credit(&["719"]), Aggregate::debit(&["949"]))
        .times(Factor::Norm("test_k"))
        .named("719", "949"),
])
.cause("Тестова причина")
.meta(warn);

#[test]
fn bounded_compares_two_balances_with_a_dated_multiplier() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(note());
            // The multiplier is a declared parameter: `App::build` checks the names of the declared
            // rules (typed-c4).
            m.norms(
                const {
                    &[engine::platform::ledger::norms::NormDef::new(
                        "test_k",
                        "Тестовий множник",
                        engine::platform::ledger::norms::NormKind::Decimal,
                        None,
                    )
                    // The test enters its versions; no built-in one (a norm «не задано» without a
                    // built-in version is an error of `build`).
                    .not_in_force_without_version()]
                },
            );
            m.rule(HALF);
        })
        .build();
    let org = org_with_policy(&mut t);
    post(
        &mut t,
        "test_note",
        org,
        "2026-03-10",
        json!({"amount": "1000"}),
    );
    // No multiplier on the date: the bound is not judged.
    assert_eq!(
        findings_of(&mut t, HALF.code, json!({})),
        Vec::<Value>::new()
    );
    t.ok(
        "norms.versions.set",
        json!({"code": "test_k", "validFrom": "2026-01-01", "value": "1.5", "legalRef": "Тест"}),
    );
    // 1 000,00 ≤ 1,5 × 1 000,00
    assert_eq!(
        findings_of(&mut t, HALF.code, json!({})),
        Vec::<Value>::new()
    );
    t.ok(
        "norms.versions.set",
        json!({"code": "test_k", "validFrom": "2026-03-01", "value": "0.5", "legalRef": "Тест"}),
    );
    // 1 000,00 > 0,5 × 1 000,00 = 500,00: excess 500,00 on 31.03
    let f = findings_of(&mut t, HALF.code, json!({"to": "2026-03-31"}));
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(f[0]["outcome"], "WARN");
    assert_eq!(f[0]["period"], "2026-03");
    assert_eq!(f[0]["key"], json!({"bound": 0, "date": "2026-03-31"}));
    assert_eq!(f[0]["details"]["subject"], "1000.00");
    assert_eq!(f[0]["details"]["limit"], "500.000");
    assert_eq!(f[0]["details"]["excess"], "500.000");
    assert_eq!(f[0]["cause"], "Тестова причина");
    // On 28.02 the multiplier is 1,5 and the note is not posted yet.
    assert_eq!(
        findings_of(&mut t, HALF.code, json!({"to": "2026-02-28"})),
        Vec::<Value>::new()
    );
}

/// Each document's header amount by its `of` (the key) ≥ 100 per key, and a key without one
/// (the pool) against the total.
fn amount_by_of(
    ctx: &CheckCtx<'_>,
    scope: &Scope<'_>,
) -> Result<std::collections::BTreeMap<Vec<String>, Decimal>> {
    let Scope::Document { doc } = scope else {
        return Ok(Default::default());
    };
    let d = ctx.read.document(&doc.id)?;
    let key = d
        .header
        .get_id("of")?
        .map(|i| i.to_string())
        .unwrap_or_default();
    Ok([(vec![key], d.header.get_amount("amount")?.decimal())].into())
}

fn hundred(
    _ctx: &CheckCtx<'_>,
    _scope: &Scope<'_>,
) -> Result<std::collections::BTreeMap<Vec<String>, Decimal>> {
    Ok([(vec![String::new()], Decimal::from(100))].into())
}

const AT_LEAST: Bounded = Bounded::per_document(
    "test.at_least_hundred",
    "Тест: сума документа не менша за 100",
    "Тестова норма, п. 1",
)
.bounds(&[
    Bound::at_least(Aggregate::Custom(amount_by_of), Aggregate::Custom(hundred))
        .unkeyed(Unkeyed::Pool),
])
.message(|b| format!("Сума {} менша за {}", b.subject, b.limit))
.meta(warn_at_commit);

#[test]
fn bounded_judges_a_document_with_the_owners_aggregates() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(note());
            m.rule(AT_LEAST);
        })
        .build();
    let org = org_with_policy(&mut t);
    let ok = post(
        &mut t,
        "test_note",
        org,
        "2026-03-10",
        json!({"amount": "150"}),
    );
    let low = post(
        &mut t,
        "test_note",
        org,
        "2026-03-11",
        json!({"amount": "40"}),
    );
    // A keyed note: its key has no minimum (only the pool does), so 0 ≥ … is not a finding of it,
    // but the pool of the minimum has no subject: 0 < 100.
    post(
        &mut t,
        "test_note",
        org,
        "2026-03-12",
        json!({"amount": "10", "of": ok}),
    );
    let f = findings_of(&mut t, AT_LEAST.code, json!({}));
    let docs: Vec<&Value> = f.iter().map(|x| &x["document"]).collect();
    assert!(!docs.contains(&&json!(ok)), "{f:?}");
    assert!(docs.contains(&&json!(low)), "{f:?}");
    let low_f = f.iter().find(|x| x["document"] == json!(low)).unwrap();
    // 100 − 40 = 60
    assert_eq!(low_f["message"], "Сума 40.00 менша за 100");
    assert_eq!(low_f["details"]["excess"], "60.00");
}

// --- Т5 RateTimesBase --------------------------------------------------------------------------

const PDFO: RateTimesBase = RateTimesBase::on(
    "test.tax_equals_rate_times_base",
    "Тест: податок = база × ставка",
    "Тестова норма, п. 1",
    TAX,
    "base",
    "amount",
    RateOf::NormFraction {
        code: "pdfo_rate",
        at: RateDate::Operation,
    },
)
.tolerance(Tolerance::Kopecks(1))
.dims(&["kind"])
.meta(warn_at_commit);

#[test]
fn rate_times_base_compares_the_amount_with_the_base_at_the_dated_rate() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.register(tax_register());
            m.document(tax_doc());
            m.rule(PDFO);
        })
        .build();
    let org = org_with_policy(&mut t);
    // 1 000,00 × 18 % = 180,00; 180,01 is within a kopeck.
    post(
        &mut t,
        "test_tax_doc",
        org,
        "2026-03-10",
        json!({"base": "1000", "amount": "180"}),
    );
    post(
        &mut t,
        "test_tax_doc",
        org,
        "2026-03-10",
        json!({"base": "1000", "amount": "180.01"}),
    );
    let off = post(
        &mut t,
        "test_tax_doc",
        org,
        "2026-03-11",
        json!({"base": "1000", "amount": "185"}),
    );
    let f = findings_of(&mut t, PDFO.code, json!({}));
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(f[0]["document"], json!(off));
    assert_eq!(f[0]["key"], json!({"line": 1, "rate": "pdfo_rate"}));
    assert_eq!(
        f[0]["details"],
        json!({"register": TAX, "kind": "PDFO", "rate": "pdfo_rate", "base": "1000.00", "amount": "185.00", "expected": "180.00", "difference": "5.00"})
    );
}

// --- Т11 NormPresent --------------------------------------------------------------------------

fn need_k(_doc: &RecorderData, m: &StoredMovement) -> Option<Demand> {
    Some(Demand::new("test_k", m.moment.date).label("Податок"))
}

const NEEDS_K: NormPresent = NormPresent::new(
    "test.k_defined",
    "Тест: множник задано на дату",
    "Тестова норма, п. 1",
    Demands::Movements {
        register: TAX,
        source: Some("primary"),
        need: need_k,
    },
    Presence::Norm,
)
.meta(warn_at_commit);

#[test]
fn param_present_reports_a_parameter_not_defined_on_the_date() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.register(tax_register());
            m.document(tax_doc());
            // A value of a parameter that no module declares is not written (D11).
            m.norms(
                const {
                    &[engine::platform::ledger::norms::NormDef::new(
                        "test_k",
                        "Тестовий множник",
                        engine::platform::ledger::norms::NormKind::Decimal,
                        None,
                    )
                    // The test enters its versions; no built-in one (a norm «не задано» without a
                    // built-in version is an error of `build`).
                    .not_in_force_without_version()]
                },
            );
            m.rule(NEEDS_K);
        })
        .build();
    let org = org_with_policy(&mut t);
    t.ok(
        "norms.versions.set",
        json!({"code": "test_k", "validFrom": "2026-03-10", "value": "1", "legalRef": "Тест"}),
    );
    let before = post(
        &mut t,
        "test_tax_doc",
        org,
        "2026-03-09",
        json!({"base": "1", "amount": "1"}),
    );
    post(
        &mut t,
        "test_tax_doc",
        org,
        "2026-03-10",
        json!({"base": "1", "amount": "1"}),
    );
    let f = findings_of(&mut t, NEEDS_K.code, json!({}));
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(f[0]["document"], json!(before));
    // The finding names a declared parameter by its label.
    assert_eq!(
        f[0]["message"],
        "Податок: норму «Тестовий множник» на 09.03.2026 не задано"
    );
    assert_eq!(f[0]["key"], json!({"what": "test_k", "date": "2026-03-09"}));
}

// --- Т12 DocTotalsMirror -----------------------------------------------------------------------

const TOTAL: DocTotalsMirror = DocTotalsMirror::on(
    "test.tax_equals_document_total",
    "Тест: податок регістру = разом документа",
    "Тестова норма, п. 1",
    TAX,
    "amount",
    Total::Header("total"),
)
.compare(Compare::Magnitude)
.names("taxAmount", "documentTotal")
.meta(bug);

#[test]
fn doc_totals_mirror_blocks_movements_off_the_total_of_the_document() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.register(tax_register());
            m.document(tax_doc());
            m.rule(TOTAL);
        })
        .build();
    let org = org_with_policy(&mut t);
    // With no total there is nothing to compare.
    post(
        &mut t,
        "test_tax_doc",
        org,
        "2026-03-10",
        json!({"base": "1", "amount": "50"}),
    );
    // the magnitudes are equal
    post(
        &mut t,
        "test_tax_doc",
        org,
        "2026-03-10",
        json!({"base": "1", "amount": "50", "total": "-50"}),
    );
    let err = post_err(
        &mut t,
        "test_tax_doc",
        org,
        "2026-03-10",
        json!({"base": "1", "amount": "50", "total": "60"}),
    );
    assert_eq!(err.code, 1008, "{}", err.message);
    let v = &err.data["violations"][0];
    assert_eq!(v["code"], TOTAL.code);
    assert_eq!(
        v["details"],
        json!({"register": TAX, "taxAmount": "50.00", "documentTotal": "60.00", "difference": "-10.00"})
    );
}

// --- Т7 Lifecycle ------------------------------------------------------------------------------

/// An item named «(закрито)» is closed from 10.03.2026.
fn item_state(ctx: &CheckCtx<'_>, item: &Id, date: NaiveDate) -> Result<Option<State>> {
    let Some(i) = ctx.read.catalog_item_opt(item)? else {
        return Ok(None);
    };
    let closed = i
        .name
        .contains("(закрито)")
        .then(|| NaiveDate::from_ymd_opt(2026, 3, 10).unwrap());
    Ok(Some(match closed {
        Some(c) if c <= date => State {
            code: "CLOSED",
            label: format!("закрито з {}", kernel::format_date_ua(c)),
        },
        _ => State {
            code: "OPEN",
            label: "відкрито".into(),
        },
    }))
}

const OPEN_ITEM: Lifecycle = Lifecycle::new(
    "test.item_open",
    "Тест: закритий об'єкт не рухається",
    "Тестова норма, п. 1",
    "item",
    item_state,
    Through::Header {
        field: "item",
        register: TAX,
    },
)
.allowed(&[("CLOSED", Permit::Expenses)])
.field("item")
.meta(business);

#[test]
fn lifecycle_refuses_a_movement_the_state_of_the_object_does_not_allow() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.register(tax_register());
            m.document(tax_doc());
            m.rule(OPEN_ITEM);
        })
        .build();
    let org = org_with_policy(&mut t);
    let item = t.goods("Склад (закрито)");
    // Before the closing: a receipt passes.
    post(
        &mut t,
        "test_tax_doc",
        org,
        "2026-03-09",
        json!({"base": "1", "amount": "1", "item": item}),
    );
    // closed: a receipt (sign +1) is refused with the field of the object
    let err = post_err(
        &mut t,
        "test_tax_doc",
        org,
        "2026-03-10",
        json!({"base": "1", "amount": "1", "item": item}),
    );
    assert_eq!(err.code, 1001, "{}", err.message);
    assert!(
        err.message.contains(
            "«Склад (закрито)» закрито з 10.03.2026 на 10.03.2026: надходження не дозволено"
        ),
        "{}",
        err.message
    );
    assert_eq!(err.data["messages"][0]["field"], "item", "{}", err.data);
    assert_eq!(err.data["messages"][0]["code"], OPEN_ITEM.code);
}

// --- Т6 CoverageByDeadline ---------------------------------------------------------------------

/// The notes without `of` are the events; their amount is due in 10 days.
fn notes(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<Event>> {
    let mut out = Vec::new();
    for d in ctx.read.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec!["test_note".into()]),
        to: area.to,
        status: Some(DocStatus::Posted),
        ascending: true,
        ..Default::default()
    })? {
        if d.header.get_id("of")?.is_some() {
            continue;
        }
        out.push(Event {
            key: json!({"note": d.id}),
            date: d.date,
            document: Some(d.id),
            amount: kernel::Exact::new(d.header.get_amount("amount")?.decimal()),
            label: format!("Довідка {}", d.number),
            deadline: None,
        });
    }
    Ok(out)
}

/// The notes `of` the event dated by the deadline cover it.
fn covers(ctx: &CheckCtx<'_>, org: &Id, e: &Event, deadline: NaiveDate) -> Result<Decimal> {
    let mut sum = Decimal::ZERO;
    for d in ctx.read.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec!["test_note".into()]),
        to: Some(deadline),
        status: Some(DocStatus::Posted),
        ..Default::default()
    })? {
        if d.header.get_id("of")? == e.document {
            sum += d.header.get_amount("amount")?.decimal();
        }
    }
    Ok(sum)
}

const COVERED: CoverageByDeadline = CoverageByDeadline::new(
    "test.note_covered",
    "Тест: довідку покрито протягом 10 днів",
    "Тестова норма, п. 1",
    notes,
    covers,
    Deadline::Days(10),
)
.report(ReportFrom::Always)
.meta(warn);

#[test]
fn coverage_warns_until_the_deadline_and_reports_the_overdue_event() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(note());
            m.rule(COVERED);
        })
        .build();
    let org = org_with_policy(&mut t);
    let event = post(
        &mut t,
        "test_note",
        org,
        "2026-03-01",
        json!({"amount": "100"}),
    );
    // 05.03: due by 11.03, so a warning until then.
    let f = findings_of(&mut t, COVERED.code, json!({"to": "2026-03-05"}));
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(f[0]["deadline"], "2026-03-11");
    assert_eq!(f[0]["details"]["missing"], "100.00");
    // 20.03: overdue, so there is no deadline any more.
    let f = findings_of(&mut t, COVERED.code, json!({"to": "2026-03-20"}));
    assert_eq!(f.len(), 1, "{f:?}");
    assert!(f[0].get("deadline").is_none(), "{f:?}");
    // After 60,00 on 09.03, 40,00 is still missing; 40,00 more on 11.03 covers it.
    post(
        &mut t,
        "test_note",
        org,
        "2026-03-09",
        json!({"amount": "60", "of": event}),
    );
    let f = findings_of(&mut t, COVERED.code, json!({"to": "2026-03-20"}));
    assert_eq!(f[0]["details"]["missing"], "40.00", "{f:?}");
    post(
        &mut t,
        "test_note",
        org,
        "2026-03-11",
        json!({"amount": "40", "of": event}),
    );
    assert_eq!(
        findings_of(&mut t, COVERED.code, json!({"to": "2026-03-20"})),
        Vec::<Value>::new()
    );
}

#[test]
fn a_deadline_moves_to_the_next_working_day_only_when_declared() {
    let t = TestApp::new();
    // 05.03.2026 + 2 days = 07.03.2026, a Saturday → Monday 09.03.2026
    let e = Event {
        key: json!({}),
        date: NaiveDate::from_ymd_opt(2026, 3, 5).unwrap(),
        document: None,
        amount: kernel::Exact::new(Decimal::ONE),
        label: String::new(),
        deadline: None,
    };
    let plain = CoverageByDeadline::new("test.x", "Х", "Н", notes, covers, Deadline::Days(2));
    let shifted = plain.shift_to_working_day(kernel::dates::is_weekday);
    t.read(|ctx| {
        assert_eq!(
            plain.deadline_of(ctx, &e).unwrap(),
            NaiveDate::from_ymd_opt(2026, 3, 7)
        );
        assert_eq!(
            shifted.deadline_of(ctx, &e).unwrap(),
            NaiveDate::from_ymd_opt(2026, 3, 9)
        );
        Ok(())
    });
}

// --- Т9 FormLine -------------------------------------------------------------------------------

/// A form that always declares 1 000,00 on its line `10`.
fn form(
    _ctx: &ReadCtx<'_>,
    _org: &Id,
    _span: &Span,
) -> Result<std::collections::BTreeMap<String, Amount>> {
    Ok([("10".to_string(), Amount::from_int(1000))].into())
}

const FORM: FormSource = FormSource {
    code: "test_form",
    compute: form,
};

fn march(_ctx: &CheckCtx<'_>, _org: &Id, _area: &Area) -> Result<Vec<Span>> {
    Ok(vec![Span::month(Period::of(
        NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(),
    ))])
}

const FORM_LINE: FormLine = FormLine::new(
    "test.form_matches_ledger",
    "Тест: рядок 10 форми = обороти 949",
    "Тестова норма, п. 1",
    march,
)
.checks(&[LineCheck::equal(
    "рядок 10",
    &[(
        1,
        Term::Lines {
            form: FORM,
            lines: &["10"],
        },
    )],
    &[(
        1,
        Term::Turnover {
            accounts: &["949"],
            side: engine::invariants::BookSide::Debit,
        },
    )],
)
.named("рядок 10", "Дт 949")])
.fix("Виправте")
.meta(|m| business(m).gate(Gate::Approve));

#[test]
fn form_line_compares_the_lines_of_a_form_with_the_books_and_gates_the_filing() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(note());
            m.rule(FORM_LINE);
        })
        .build();
    let org = org_with_policy(&mut t);
    post(
        &mut t,
        "test_note",
        org,
        "2026-03-10",
        json!({"amount": "1000"}),
    );
    assert_eq!(
        findings_of(&mut t, FORM_LINE.code, json!({})),
        Vec::<Value>::new()
    );
    post(
        &mut t,
        "test_note",
        org,
        "2026-03-11",
        json!({"amount": "500"}),
    );
    // 1 000,00 − 1 500,00 = −500,00
    let f = findings_of(&mut t, FORM_LINE.code, json!({}));
    assert_eq!(f.len(), 1, "{f:?}");
    // A blocking outcome: a violation of `integrity.start`.
    assert_eq!(f[0]["code"], FORM_LINE.code);
    assert_eq!(
        f[0]["details"],
        json!({"part": "рядок 10", "left": "1000.00", "right": "1500.00", "difference": "-500.00", "from": "2026-03-01", "to": "2026-03-31"})
    );
    // The gate of the filing: a blocking outcome refuses the filing with the text and the fix.
    let span = Span::month(Period::of(NaiveDate::from_ymd_opt(2026, 3, 1).unwrap()));
    let filing = t.read(|ctx| FORM_LINE.filing(ctx, &org, &span));
    assert_eq!(filing.errors().len(), 1, "{filing:?}");
    assert!(filing.errors()[0].ends_with(" Виправте"), "{filing:?}");
    assert!(filing.warnings().is_empty());
    // The sums of the terms.
    let right = t.read(|ctx| {
        let check = CheckCtx::new(*ctx)?;
        sum_of(&check, &org, &span, FORM_LINE.checks[0].right)
    });
    assert_eq!(right, Amount::from_int(1500));
}

// --- Т10 DocRecompute --------------------------------------------------------------------------

#[test]
fn doc_recompute_reports_a_posting_that_does_not_reproduce() {
    let counter = Arc::new(AtomicI64::new(100));
    let c = counter.clone();
    let mut t = TestApp::builder()
        .configure(move |m| {
            m.document(note());
            let c = c.clone();
            // A posting that reads a counter (as a posting that reads the day of the call would).
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new("test_drift", "Дрейф", "Дрейф", "test").writes_entries(),
                    move |_ctx, _doc| {
                        let amount = c.fetch_add(1, Ordering::SeqCst);
                        let mut set = MovementSet::new();
                        set.entry(GlEntry::new("949", "719", Amount::from_int(amount)));
                        Ok(set)
                    },
                )
                .checked(),
            );
            m.rule(
                DocRecompute::of(
                    "test.reposts_identically",
                    "Тест: перепроведення відтворює рухи",
                    "Тестова норма, п. 1",
                    &["test_note", "test_drift"],
                )
                .sources(&["primary"])
                .meta(warn),
            );
        })
        .build();
    let org = org_with_policy(&mut t);
    post(
        &mut t,
        "test_note",
        org,
        "2026-03-10",
        json!({"amount": "1000"}),
    );
    let drift = post(&mut t, "test_drift", org, "2026-03-11", json!({}));
    let f = findings_of(&mut t, "test.reposts_identically", json!({}));
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(f[0]["document"], json!(drift));
    assert_eq!(
        f[0]["details"],
        json!({"sources": ["primary"], "failure": null})
    );
    // The dry run kept nothing: the drifting document still has its first amount.
    assert_eq!(
        t.entry_triples(drift),
        vec![("949".into(), "719".into(), Amount::from_int(100))]
    );
}
