//! The mapping from the chart of accounts (Наказ 291) to statement lines, as
//! `statements.mapping.get` publishes it: a view of the editions of the forms 1-м, 2-м and 2-мс in
//! force for the year 2026 ([`crate::model::edition`] holds every edition, and
//! `statements.edition.list` publishes them all).

use serde::Serialize;
use serde::ser::{SerializeSeq, Serializer};

pub use crate::model::edition::{Element, Framework};
pub use crate::queries::compute::{
    ELEMENT_ACCOUNTS_8, ELEMENT_COST_ACCOUNTS, ELEMENT_INTERNAL, EXCLUDED as BS_EXCLUDED,
    element_of_corr,
};

/// Editions published by `statements.mapping.get`.
pub const BALANCE_EDITION: &str = "1-м@2026.1";
pub const INCOME_EDITION: &str = "2-м@2026.1";
pub const MICRO_INCOME_EDITION: &str = "2-мс@2026.1";

/// Version of the mapping (returned by `statements.mapping.get`).
pub const MAPPING_VERSION: &str = "1-м@2026.1, 2-м@2026.1, 2-мс@2026.1";

/// Which part of an edition a static of this module serializes.
#[derive(Debug, Clone, Copy)]
enum Part {
    Lines,
    Rules,
    Memos,
}

/// A part of an embedded edition, serialized on demand (a field of the output of
/// `statements.mapping.get`).
#[derive(Debug, Clone, Copy)]
pub struct EditionPart {
    edition: &'static str,
    part: Part,
}

impl Serialize for EditionPart {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let Some(ed) = crate::model::edition::by_id(self.edition) else {
            return s.serialize_seq(Some(0))?.end();
        };
        match self.part {
            Part::Lines => ed.lines.serialize(s),
            Part::Rules => ed.map.serialize(s),
            Part::Memos => {
                let memos: Vec<_> = ed
                    .lines
                    .iter()
                    .filter(|l| l.kind == crate::model::edition::LineKind::Memo)
                    .collect();
                let mut seq = s.serialize_seq(Some(memos.len()))?;
                for m in memos {
                    seq.serialize_element(m)?;
                }
                seq.end()
            }
        }
    }
}

/// Lines of form 1-м (edition 2026.1).
pub static BS_LINES: EditionPart = EditionPart {
    edition: BALANCE_EDITION,
    part: Part::Lines,
};
/// Mapping rules of form 1-м.
pub static BS_RULES: EditionPart = EditionPart {
    edition: BALANCE_EDITION,
    part: Part::Rules,
};
/// «у тому числі» lines of form 1-м with their rules.
pub static BS_MEMOS: EditionPart = EditionPart {
    edition: BALANCE_EDITION,
    part: Part::Memos,
};
/// Lines of form 2-м.
pub static IS_LINES: EditionPart = EditionPart {
    edition: INCOME_EDITION,
    part: Part::Lines,
};
/// Lines of form 2-мс.
pub static IS_LINES_MICRO: EditionPart = EditionPart {
    edition: MICRO_INCOME_EDITION,
    part: Part::Lines,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn published_editions_exist() {
        for id in [BALANCE_EDITION, INCOME_EDITION, MICRO_INCOME_EDITION] {
            assert!(crate::model::edition::by_id(id).is_some(), "{id}");
        }
        let v = serde_json::to_value(BS_RULES).unwrap();
        assert!(v.as_array().unwrap().len() > 50);
        let v = serde_json::to_value(BS_MEMOS).unwrap();
        let codes: BTreeSet<&str> = v
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|m| m["code"].as_str())
            .collect();
        assert_eq!(codes, ["1103", "1136", "1621"].into_iter().collect());
    }

    /// Every leaf account of the balance sheet classes of the standard chart has an explicit
    /// (non-fallback) rule in every balance sheet edition.
    #[test]
    fn every_balance_leaf_is_mapped_explicitly() {
        let chart = engine::Chart::from_accounts(engine::accounts::chart_291());
        for ed in crate::model::edition::all()
            .iter()
            .filter(|e| e.kind == crate::model::edition::FormKind::Balance)
        {
            let mut unmapped = Vec::new();
            for a in chart.all() {
                if a.off_balance
                    || BS_EXCLUDED.contains(&a.code.as_str())
                    || !chart.is_leaf(&a.code)
                {
                    continue;
                }
                match ed.map_rule(&a.code, |_| None) {
                    Some(r) if !r.fallback => {}
                    _ => unmapped.push(a.code.clone()),
                }
            }
            assert!(unmapped.is_empty(), "{}: {unmapped:?}", ed.id());
        }
    }

    /// Every leaf of classes 7 and 9 (except 79 and 91, distributed to 23) belongs to exactly
    /// one turnover line of each income statement edition (memo lines aside).
    #[test]
    fn income_statement_covers_every_result_account_once() {
        use crate::model::edition::{LineKind, Rule};
        let chart = engine::Chart::from_accounts(engine::accounts::chart_291());
        for ed in crate::model::edition::all()
            .iter()
            .filter(|e| e.kind == crate::model::edition::FormKind::Income)
        {
            for a in chart.all() {
                let class = a.code.chars().next().unwrap();
                if !(class == '7' || class == '9') || !chart.is_leaf(&a.code) {
                    continue;
                }
                if a.code.starts_with("79") || a.code == "91" {
                    continue;
                }
                let n = ed
                    .lines
                    .iter()
                    .filter(|l| l.kind == LineKind::Accounts)
                    .filter(|l| {
                        l.rules.iter().any(|r| match r {
                            Rule::Turnover {
                                accounts,
                                exclude,
                                corr,
                                ..
                            } => {
                                corr.is_empty()
                                    && accounts.iter().any(|p| a.code.starts_with(p.as_str()))
                                    && !exclude.iter().any(|p| a.code.starts_with(p.as_str()))
                            }
                            _ => false,
                        })
                    })
                    .count();
                // 705 (insurers) is not a line of form 2
                let expected = usize::from(!(ed.form == "2" && a.code.starts_with("705")));
                assert_eq!(n, expected, "{}: account {} in {n} lines", ed.id(), a.code);
            }
        }
    }
}
