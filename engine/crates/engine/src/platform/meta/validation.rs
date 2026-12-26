//! Generic metadata-driven validation and display enrichment of JSON objects.

use kernel::{Amount, Id, KernelError, Price, Qty, Rate};
use rusqlite::OptionalExtension;
use serde_json::Value;

use crate::ctx::ReadCtx;
use crate::error::{Error, FieldError, Result};
use crate::fields::{Fields, Row};
use crate::meta::{FieldKind, FieldMeta};

pub(crate) fn path(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}.{name}")
    }
}

pub(crate) fn message(row_label: Option<&str>, text: String) -> String {
    match row_label {
        Some(l) => format!("{l}: {}", lowercase_first(&text)),
        None => text,
    }
}

fn lowercase_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

pub(crate) fn blank(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.trim().is_empty(),
        Some(Value::Array(a)) => a.is_empty(),
        Some(Value::Bool(_) | Value::Number(_) | Value::Object(_)) => false,
    }
}

/// Whether an id refers to an existing catalog item or document, honouring `ref_type`.
pub(crate) fn reference_exists(ctx: &ReadCtx<'_>, ref_type: Option<&str>, id: &Id) -> Result<bool> {
    let conn = ctx.conn();
    let catalog_type: Option<String> = conn
        .prepare_cached("SELECT type FROM pri_core_catalog_items WHERE id = ?1")?
        .query_row([id], |r| r.get(0))
        .optional()?;
    let doc_type: Option<String> = if catalog_type.is_none() {
        conn.prepare_cached("SELECT type FROM pri_core_documents WHERE id = ?1")?
            .query_row([id], |r| r.get(0))
            .optional()?
    } else {
        None
    };
    Ok(match ref_type {
        None => catalog_type.is_some() || doc_type.is_some(),
        Some("document") => doc_type.is_some(),
        Some(t) => catalog_type.as_deref() == Some(t) || doc_type.as_deref() == Some(t),
    })
}

/// Parses a value of a fixed-scale numeric kind; `None` when it is valid and within the limits
/// of its type, otherwise the problem text (lowercase, for «Поле «…»: …»).
fn number_problem(kind: FieldKind, v: &Value) -> Option<String> {
    fn check<T>(text: &str, invalid: &str) -> Option<String>
    where
        T: std::str::FromStr<Err = KernelError>,
    {
        match text.parse::<T>() {
            Ok(_) => None,
            Err(KernelError::OutOfRange { limit, .. }) => {
                Some(format!("значення перевищує допустиму межу ±{limit}"))
            }
            Err(_) => Some(invalid.to_string()),
        }
    }
    type Check = fn(&str, &str) -> Option<String>;
    let (invalid, check): (&str, Check) = match kind {
        FieldKind::Amount => ("некоректна сума", check::<Amount>),
        FieldKind::Qty => ("некоректна кількість", check::<Qty>),
        FieldKind::Price => ("некоректна ціна", check::<Price>),
        FieldKind::Rate => ("некоректний курс", check::<Rate>),
        // Not a fixed-scale number: checked by its own rule, if any.
        FieldKind::String
        | FieldKind::Text
        | FieldKind::Int
        | FieldKind::Decimal
        | FieldKind::Date
        | FieldKind::Period
        | FieldKind::Bool
        | FieldKind::Enum
        | FieldKind::Ref
        | FieldKind::Account
        | FieldKind::Composite
        | FieldKind::Analytics
        | FieldKind::CostAddress
        | FieldKind::AnalyticsSplit => return None,
    };
    let text = match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => {
            return Some(invalid.to_string());
        }
    };
    check(&text, invalid)
}

/// Checks that the values of numeric fields (amount, qty, price, rate) are within the limits of
/// their types. Used after a recalculation: computed values (e.g. price × quantity) may exceed
/// the limits although every entered value is within them.
pub(crate) fn check_number_limits(
    fields: &[FieldMeta],
    values: &Row,
    prefix: &str,
    row_label: Option<&str>,
    errors: &mut Vec<FieldError>,
) {
    for f in fields {
        let Some(v) = values.get(&f.name).filter(|v| !blank(Some(v))) else {
            continue;
        };
        if let Some(problem) = number_problem(f.kind, v) {
            errors.push(FieldError::new(
                path(prefix, &f.name),
                message(row_label, format!("Поле «{}»: {problem}", f.label)),
            ));
        }
    }
}

/// Validates values against field metadata: formats always, required fields when
/// `check_required`. Messages are appended to `errors`; paths are `prefix.name`.
pub(crate) fn validate_values(
    ctx: &ReadCtx<'_>,
    fields: &[FieldMeta],
    values: &Row,
    prefix: &str,
    row_label: Option<&str>,
    check_required: bool,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    validate(
        Some(ctx),
        fields,
        values,
        prefix,
        row_label,
        check_required,
        errors,
    )
}

/// [`validate_values`] without the database: checks the kind of every value (an enumeration,
/// yes/no, a date, a number, …), whose errors a method's input check reports along with the others
/// (the module options in `policy.set`). References and accounts are read from the database, so
/// they are not checked here.
pub(crate) fn validate_kinds(
    fields: &[FieldMeta],
    values: &Row,
    prefix: &str,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    validate(None, fields, values, prefix, None, false, errors)
}

/// The required parts of cost address `f` that its account has: an empty value of a kind the
/// account keeps as a subconto is an error of that part (`<path>.analytics.<код>`). A kind the
/// account does not have requires nothing (account 23 has the item of expenses, account 20 does
/// not).
fn required_parts(
    ctx: &ReadCtx<'_>,
    f: &FieldMeta,
    address: &crate::analytics::CostAddress,
    path: &str,
    row_label: Option<&str>,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    if !f.parts.iter().any(|p| p.required) {
        return Ok(());
    }
    let chart = ctx.chart()?;
    let Some(account) = chart.get(address.account.code()) else {
        return Ok(());
    };
    for part in f.parts.iter().filter(|p| p.required) {
        let Some(kind) = part.name.strip_prefix("analytics.") else {
            continue;
        };
        if account.subconto.iter().any(|k| k == kind) && address.analytics.get(kind).is_none() {
            errors.push(
                FieldError::new(
                    format!("{path}.{}", part.name),
                    message(row_label, format!("Не заповнено поле «{}»", part.label)),
                )
                .with_code("REQUIRED")
                .with_rule("required", Value::Null),
            );
        }
    }
    Ok(())
}

/// [`validate_values`]; with `base` `None`, checks the kinds only ([`validate_kinds`]).
fn validate(
    base: Option<&ReadCtx<'_>>,
    fields: &[FieldMeta],
    values: &Row,
    prefix: &str,
    row_label: Option<&str>,
    check_required: bool,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    for f in fields {
        let p = path(prefix, &f.name);
        let v = values.get(&f.name);
        let Some(v) = v.filter(|v| !blank(Some(v))) else {
            if check_required && f.required {
                let text = match &f.blank_text {
                    Some(text) => text.clone(),
                    None => format!("Не заповнено поле «{}»", f.label),
                };
                errors.push(
                    FieldError::new(p, message(row_label, text))
                        .with_code("REQUIRED")
                        .with_rule("required", Value::Null),
                );
            }
            continue;
        };
        // A list of values (`FieldMeta::multiple`): each element is checked by the field kind, with
        // one error per message under the field path (a single value is a list of one, as the typed
        // `Vec<T>` reads it).
        if f.multiple
            && let Value::Array(items) = v
        {
            let mut single = f.clone();
            single.multiple = false;
            let mut own = Vec::new();
            for item in items {
                let mut one = Row::new();
                one.insert(f.name.clone(), item.clone());
                validate(
                    base,
                    std::slice::from_ref(&single),
                    &one,
                    prefix,
                    row_label,
                    false,
                    &mut own,
                )?;
            }
            for e in own {
                if !errors
                    .iter()
                    .any(|x| x.field == e.field && x.message == e.message)
                {
                    errors.push(e);
                }
            }
            continue;
        }
        let bad = |what: &str| {
            FieldError::new(
                p.clone(),
                message(row_label, format!("Поле «{}»: {what}", f.label)),
            )
        };
        match f.kind {
            FieldKind::String | FieldKind::Text => {
                if !matches!(v, Value::String(_) | Value::Number(_)) {
                    errors.push(bad("очікується текст"));
                } else if f.semantic == Some(crate::meta::FieldSemantic::Iban)
                    && let Some(problem) =
                        kernel::requisites::iban_problem(&values.text_of(&f.name, &f.label)?)
                {
                    // The single IBAN policy (ISO 13616): every field with this semantic gets the
                    // same error, with the same text as the API's LIVR rule `iban`.
                    errors.push(
                        bad(&problem)
                            .with_code("WRONG_IBAN")
                            .with_rule("iban", Value::Null),
                    );
                }
            }
            FieldKind::Int => {
                if values.opt_i64(&f.name).is_err() {
                    errors.push(bad("очікується ціле число").with_code("NOT_INTEGER"));
                }
            }
            FieldKind::Decimal => {
                if values.opt_decimal(&f.name).is_err() {
                    errors.push(bad("некоректне число"));
                }
            }
            FieldKind::Amount | FieldKind::Qty | FieldKind::Price | FieldKind::Rate => {
                if let Some(problem) = number_problem(f.kind, v) {
                    errors.push(bad(&problem));
                }
            }
            FieldKind::Date => {
                if values.get_date(&f.name).is_err() {
                    errors.push(
                        bad("некоректна дата (очікується РРРР-ММ-ДД)").with_code("WRONG_DATE"),
                    );
                }
            }
            FieldKind::Period => {
                if values.get_period(&f.name).is_err() {
                    errors.push(
                        bad("некоректний місяць (очікується РРРР-ММ)").with_code("WRONG_PERIOD"),
                    );
                }
            }
            FieldKind::Bool => {
                if !matches!(v, Value::Bool(_)) {
                    errors.push(bad("очікується так/ні"));
                }
            }
            // The parts are checked when the value is normalized (`engine::typed::composite`).
            FieldKind::Composite => {
                if !matches!(v, Value::String(_) | Value::Object(_)) {
                    errors.push(bad("очікується текст або об'єкт частин"));
                }
            }
            // The block «Аналітика» and «Адреса витрат»: their shape here, the values by the rules
            // of the organization at the posting (`analytics::doc`).
            FieldKind::Analytics => {
                if let Err(e) =
                    <crate::analytics::Analytics as crate::typed::FieldValue>::read_value(
                        &p,
                        Some(v),
                    )
                {
                    errors.extend(shape_errors(e, &bad));
                }
            }
            // The parts of «Розподілити рядок» are checked with their target: the metadata of the
            // target checks the place of each part (`analytics::split::errors`).
            FieldKind::AnalyticsSplit => {}
            FieldKind::CostAddress => {
                // A shape check only: the account may still be blank (a document rule sets it);
                // required parts are checked for an address with its account.
                if let Err(e) = crate::analytics::CostAddress::check_shape(&p, v) {
                    errors.extend(shape_errors(e, &bad));
                } else if check_required
                    && let Some(ctx) = base
                    && let Ok(Some(address)) =
                        <crate::analytics::CostAddress as crate::typed::FieldValue>::read_value(
                            &p,
                            Some(v),
                        )
                {
                    required_parts(ctx, f, &address, &p, row_label, errors)?;
                }
            }
            FieldKind::Enum => {
                // saturate(reported): a damaged value (no text) is reported as the error of the field below
                let Ok(s) = values.text_of(&f.name, &f.label) else {
                    errors.push(bad("очікується текст"));
                    continue;
                };
                let ok = f
                    .enum_values
                    .as_ref()
                    .is_none_or(|vals| vals.iter().any(|e| e.value == s));
                if !ok {
                    errors.push(
                        bad(&format!("недопустиме значення «{s}»"))
                            .with_code("NOT_ALLOWED_VALUE")
                            .with_rule(
                                "one_of",
                                Value::from_iter(
                                    f.enum_values
                                        .iter()
                                        .flatten()
                                        .map(|e| Value::String(e.value.clone())),
                                ),
                            ),
                    );
                }
            }
            FieldKind::Ref => match values.get_id(&f.name) {
                // saturate(reported): a damaged reference is this error of the field (the validation)
                Err(_) => errors.push(bad("некоректне посилання")),
                Ok(Some(id)) => {
                    if let Some(ctx) = base
                        && !reference_exists(ctx, f.ref_type.as_deref(), &id)?
                    {
                        errors.push(bad("обраний елемент не знайдено").with_code("NOT_FOUND"));
                    }
                }
                Ok(None) => {}
            },
            FieldKind::Account => {
                // saturate(reported): a damaged value (no text) is reported as the error of the field below
                let Ok(code) = values.text_of(&f.name, &f.label) else {
                    errors.push(bad("очікується код рахунку"));
                    continue;
                };
                if let Some(ctx) = base
                    && ctx.account(code.trim())?.is_none()
                {
                    errors.push(bad(&format!("рахунок «{code}» відсутній у плані рахунків")));
                }
            }
        }
    }
    Ok(())
}

/// Warnings for fields with check-digit validation ([`FieldMeta::check`]). Values are not changed
/// and nothing is blocked; paths are `prefix.name`. The checks are those registered for the check's
/// semantic ([`crate::AppBuilder::field_check`]); a check without a registered function gives no
/// warnings.
pub(crate) fn check_warnings(
    app: &crate::app::App,
    fields: &[FieldMeta],
    values: &Row,
    prefix: &str,
    row_label: Option<&str>,
    warnings: &mut Vec<FieldError>,
) {
    for f in fields {
        let Some(check) = f.check else { continue };
        let Some(run) = app.field_check(crate::meta::FieldSemantic::of_check(check)) else {
            continue;
        };
        // saturate(reported): a damaged value (no text) is reported as an error by the field
        // validation (`validate`)
        let Ok(value) = values.text_of(&f.name, &f.label) else {
            continue;
        };
        if let Some(n) = run(&value) {
            // The notice with its code and action, on the path of the field and with the label of
            // its row.
            let mut e = n.into_field_error();
            e.field = path(prefix, &f.name);
            e.message = message(row_label, e.message);
            warnings.push(e);
        }
    }
}

/// Shape errors of an analytics block or a cost address read by its value type; the messages for
/// paths inside the block are passed through unchanged.
fn shape_errors(e: Error, bad: &dyn Fn(&str) -> FieldError) -> Vec<FieldError> {
    let Error::Validation { messages } = e else {
        return vec![bad(&e.to_string())];
    };
    messages
}

/// Adds `name$` display values: references by the presentation of their catalog (a classifier
/// «код назва», [`ReadCtx::ref_presentation`]), account names, enum labels.
pub(crate) fn enrich(ctx: &ReadCtx<'_>, fields: &[FieldMeta], row: &mut Row) -> Result<()> {
    for f in fields {
        let key = format!("{}$", f.name);
        match f.kind {
            FieldKind::Ref => {
                let id = row.text_of(&f.name, &f.label)?;
                if !id.is_empty() {
                    let text = ctx.ref_presentation(f.ref_type.as_deref(), &id)?;
                    row.insert(key, Value::String(text));
                }
            }
            FieldKind::Account => {
                let code = row.text_of(&f.name, &f.label)?;
                if !code.is_empty()
                    && let Some(a) = ctx.account(&code)?
                {
                    row.insert(key, Value::String(a.name));
                }
            }
            FieldKind::Enum => {
                let v = row.text_of(&f.name, &f.label)?;
                if !v.is_empty() {
                    row.insert(key, Value::String(f.enum_label(&v).to_string()));
                }
            }
            // The value is its own presentation.
            FieldKind::String
            | FieldKind::Text
            | FieldKind::Int
            | FieldKind::Decimal
            | FieldKind::Amount
            | FieldKind::Qty
            | FieldKind::Price
            | FieldKind::Rate
            | FieldKind::Date
            | FieldKind::Period
            | FieldKind::Bool
            | FieldKind::Composite => {}
            // «розподілено: 3 частини»: the row cell shows the split
            FieldKind::AnalyticsSplit => {
                if let Some(v) = row.get(&f.name) {
                    let text = crate::analytics::split::text(v);
                    if !text.is_empty() {
                        row.insert(key, Value::String(text));
                    }
                }
            }
            // The names of the values (and the account of an address), as a reference shows them:
            // for the whole block and for each value by its path
            // (`expense.analytics.expense_item$`), so a column of one kind shows a name without
            // asking for the card.
            FieldKind::Analytics | FieldKind::CostAddress => {
                if let Some(v) = row.get(&f.name) {
                    match crate::analytics::doc::block_names(ctx, f.kind, v) {
                        Ok(names) => {
                            let text = names.text();
                            for (path, name) in names.values {
                                row.insert(format!("{}.{path}$", f.name), Value::String(name));
                            }
                            // An empty block has no display.
                            if !text.is_empty() {
                                row.insert(key, Value::String(text));
                            }
                        }
                        // A value that does not fit the block's shape: field validation reports it
                        // (just as `normalize_values` leaves a malformed number).
                        Err(Error::Validation { .. }) => {}
                        Err(e) => return Err(e),
                    }
                }
            }
        }
    }
    Ok(())
}

/// Normalizes numeric values to canonical strings with the type scale (`"12.5"` → `"12.50"`),
/// leaving malformed values untouched (they are reported by validation).
pub(crate) fn normalize_values(fields: &[FieldMeta], row: &mut Row) {
    for f in fields {
        let canonical = match f.kind {
            FieldKind::Amount => row
                .opt_amount(&f.name)
                // saturate(input): a damaged value is left untouched here: validation reports it
                .ok()
                .flatten()
                .map(|v| v.to_string()),
            // saturate(input): a damaged value is left untouched here: validation reports it
            FieldKind::Qty => row.opt_qty(&f.name).ok().flatten().map(|v| v.to_string()),
            // saturate(input): a damaged value is left untouched here: validation reports it
            FieldKind::Price => row.opt_price(&f.name).ok().flatten().map(|v| v.to_string()),
            // saturate(input): a damaged value is left untouched here: validation reports it
            FieldKind::Rate => row.opt_rate(&f.name).ok().flatten().map(|v| v.to_string()),
            // no canonical scale
            FieldKind::String
            | FieldKind::Text
            | FieldKind::Int
            | FieldKind::Decimal
            | FieldKind::Date
            | FieldKind::Period
            | FieldKind::Bool
            | FieldKind::Enum
            | FieldKind::Ref
            | FieldKind::Account
            | FieldKind::Composite
            | FieldKind::Analytics
            | FieldKind::CostAddress
            | FieldKind::AnalyticsSplit => None,
        };
        if let Some(c) = canonical {
            row.insert(f.name.clone(), Value::String(c));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::FieldMeta;
    use crate::testing::TestApp;
    use serde_json::json;

    #[test]
    fn normalize_canonicalizes_numbers() {
        let fields = vec![
            FieldMeta::amount("a", "A"),
            FieldMeta::qty("q", "Q"),
            FieldMeta::price("p", "P"),
            FieldMeta::amount("bad", "B"),
        ];
        let mut row: Row =
            serde_json::from_value(json!({"a": "1,5", "q": 2, "p": "3", "bad": "x"})).unwrap();
        normalize_values(&fields, &mut row);
        assert_eq!(
            Value::Object(row),
            json!({"a": "1.50", "q": "2.000", "p": "3.0000", "bad": "x"})
        );
    }

    /// A list of values (`FieldMeta::multiple`) is checked element by element by the field kind,
    /// with one error per message under the field path.
    #[test]
    fn a_list_is_checked_element_by_element() {
        let t = TestApp::new();
        let fields = vec![FieldMeta::account("accs", "Рахунки").multiple()];
        let check = |v: Value| {
            let row: Row = serde_json::from_value(json!({"accs": v})).unwrap();
            let mut errors = Vec::new();
            t.read(|ctx| validate_values(ctx, &fields, &row, "policy", None, false, &mut errors));
            errors
                .into_iter()
                .map(|e| (e.field, e.message))
                .collect::<Vec<_>>()
        };
        assert!(check(json!(["14", "361"])).is_empty());
        assert_eq!(
            check(json!(["14", "1x", "1x", "9y"])),
            [
                (
                    "policy.accs".to_string(),
                    "Поле «Рахунки»: рахунок «1x» відсутній у плані рахунків".to_string()
                ),
                (
                    "policy.accs".to_string(),
                    "Поле «Рахунки»: рахунок «9y» відсутній у плані рахунків".to_string()
                ),
            ]
        );
        // A single value is a list of one.
        assert_eq!(check(json!("1x")).len(), 1);
    }

    #[test]
    fn validate_and_enrich() {
        let mut t = TestApp::new();
        let cp = t.counterparty("Альфа");
        let fields = vec![
            FieldMeta::reference("cp", "Контрагент", "counterparty").required(),
            FieldMeta::account("acc", "Рахунок"),
            FieldMeta::enumeration("e", "Вид", &[("x", "Ікс")]),
            FieldMeta::boolean("b", "Прапорець"),
            FieldMeta::date("d", "Дата"),
            FieldMeta::int("n", "Число"),
            FieldMeta::text("s", "Текст"),
        ];
        let good: Row = serde_json::from_value(json!({"cp": cp, "acc": "361", "e": "x", "b": true, "d": "2026-01-01", "n": "5", "s": "т"})).unwrap();
        let mut errors = Vec::new();
        t.read(|ctx| validate_values(ctx, &fields, &good, "", None, true, &mut errors));
        assert!(errors.is_empty(), "{errors:?}");
        let bad: Row = serde_json::from_value(
            json!({"acc": "999", "e": "y", "b": "так", "d": "01.01.2026", "n": "1.5", "s": true}),
        )
        .unwrap();
        let mut errors = Vec::new();
        t.read(|ctx| {
            validate_values(
                ctx,
                &fields,
                &bad,
                "rows[0]",
                Some("Рядки, рядок 1"),
                true,
                &mut errors,
            )
        });
        let fields_with_errors: Vec<&str> = errors.iter().map(|e| e.field.as_str()).collect();
        assert_eq!(
            fields_with_errors,
            vec![
                "rows[0].cp",
                "rows[0].acc",
                "rows[0].e",
                "rows[0].b",
                "rows[0].d",
                "rows[0].n",
                "rows[0].s"
            ]
        );
        assert_eq!(
            errors[0].message,
            "Рядки, рядок 1: не заповнено поле «Контрагент»"
        );
        let mut row = good.clone();
        t.read(|ctx| enrich(ctx, &fields, &mut row));
        assert_eq!(row["cp$"], "Альфа");
        assert_eq!(row["acc$"], "Розрахунки з вітчизняними покупцями");
        assert_eq!(row["e$"], "Ікс");
    }
}
