//! The calculation stamp of a document paid by an average: what its fill read and reported, so that
//! an open document does not compute its average again while nothing it read has changed («клік
//! дешевий»).
//!
//! The fill of the sick leave, the maternity leave and «Оплата за середнім заробітком» computes the
//! average and the amounts, and writes the stamp to the hidden field [`STAMP_FIELD`]: the
//! fingerprint of every base period it read (`BasePrint` of the averages, built by the average from
//! its own base and stored as serialized), a digest of the document itself, and the warnings of
//! that calculation, both about the gaps in the base and about the amounts. The warnings of the
//! open document (`DocumentType::check`, [`Phase::Edit`]) come from the stamp if the document is
//! the one stamped and the fingerprints of the current data equal those in the stamp ([`stamped`]):
//! there is no average and no fill. Otherwise the calculation runs in full: the current average,
//! «Розрахунок застарів» of `payroll.average_up_to_date` (`average_check::stale` of the personnel
//! records) and the amounts again. The posting right after the fill ([`Phase::Commit`]) takes the
//! rejection from the stamp the same way, because its base is the base of the fill. The closing
//! check `payroll.average_up_to_date` reads the data in full.
//!
//! The verdict «застаріло» that a saved document keeps is stored apart from this stamp.

use engine::prelude::*;

use crate::domain::digest::Digest;

/// The key of the hidden stamp field on documents paid by an average.
pub const STAMP_FIELD: &str = "averageStamp";
/// Its label.
pub const STAMP_LABEL: &str = "Відбиток розрахунку середнього заробітку";

/// The warnings from the calculation of a document paid by an average, grouped by where the form
/// shows them: those for its base period
/// ([`crate::payroll::calc::average::AverageResult::gap_warnings`]) and those for its sums (for a
/// dismissal, the gaps of the second average, the one for the severance). Also why its posting is
/// rejected (the base is not accrued yet, or there is less than a month of employment); `None` if
/// it can be posted.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CalcWarnings {
    #[serde(default)]
    pub base: Vec<FieldError>,
    #[serde(default)]
    pub sums: Vec<FieldError>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<FieldError>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stamp {
    /// The digest of the document stamped: its date, header (the stamp left out) and tables.
    doc: Digest,
    prints: Vec<serde_json::Value>,
    warnings: CalcWarnings,
}

/// A digest of what the document contains: a form edited but not yet filled does not match the
/// stamped one. Keys are taken in sorted order, not in the order a store or a client kept them.
fn doc_digest(doc: &Document) -> Digest {
    let mut header = doc.header.clone();
    header.remove(STAMP_FIELD);
    let tables: serde_json::Map<String, serde_json::Value> = doc
        .tables
        .iter()
        .map(|(k, rows)| {
            let rows = rows
                .iter()
                .cloned()
                .map(serde_json::Value::Object)
                .collect();
            (k.clone(), serde_json::Value::Array(rows))
        })
        .collect();
    let mut text = String::new();
    canonical(
        &serde_json::json!([doc.date, doc.org, header, tables]),
        &mut text,
    );
    Digest::of(&text)
}

/// Writes `v` as JSON with the keys of every object sorted.
fn canonical(v: &serde_json::Value, out: &mut String) {
    match v {
        serde_json::Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for k in keys {
                out.push_str(&serde_json::Value::String(k.clone()).to_string());
                out.push(':');
                canonical(&map[k], out);
                out.push(',');
            }
            out.push('}');
        }
        serde_json::Value::Array(items) => {
            out.push('[');
            for i in items {
                canonical(i, out);
                out.push(',');
            }
            out.push(']');
        }
        serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::String(_) => out.push_str(&v.to_string()),
    }
}

/// Writes the stamp of the calculation that the fill has just made. `prints` are the fingerprints
/// of the base periods it read ([`AverageInputs::base_print`]); `warnings` are what the open
/// document warns about. This is the last write of the fill, so the digest covers the filled
/// document.
pub fn put(
    doc: &mut Document,
    prints: Vec<serde_json::Value>,
    warnings: CalcWarnings,
) -> Result<()> {
    doc.header.remove(STAMP_FIELD);
    let stamp = Stamp {
        doc: doc_digest(doc),
        prints,
        warnings,
    };
    let text = serde_json::to_string(&stamp).map_err(|e| Error::internal(e.to_string()))?;
    doc.header
        .insert(STAMP_FIELD.to_string(), serde_json::Value::String(text));
    Ok(())
}

/// Drops the stamp, for a fill that computed nothing (no employee, no dates) or whose calculation
/// is not the document's own (an extension of a maternity leave pays the average of the first one).
pub fn clear(doc: &mut Document) {
    doc.header.remove(STAMP_FIELD);
}

/// Returns the warnings of the stamped calculation while the stamp still holds: the document is the
/// one stamped, and `stands` confirms that its fingerprints match the current data
/// (`crate::payroll::calc::average::AverageInputs::stands`). `None` means compute the calculation
/// in full.
pub fn stamped(
    doc: &Document,
    stands: impl FnOnce(&[serde_json::Value]) -> Result<bool>,
) -> Result<Option<CalcWarnings>> {
    let Some(text) = doc
        .header
        .get(STAMP_FIELD)
        .and_then(serde_json::Value::as_str)
    else {
        return Ok(None);
    };
    let Ok(stamp) = serde_json::from_str::<Stamp>(text) else {
        return Ok(None);
    };
    if stamp.doc != doc_digest(doc) || !stands(&stamp.prints)? {
        return Ok(None);
    }
    Ok(Some(stamp.warnings))
}
