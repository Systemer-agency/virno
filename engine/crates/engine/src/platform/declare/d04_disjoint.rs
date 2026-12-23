//! D04: module namespaces do not overlap, and no prefix a module declares is the code of another
//! module. A violation is an error of `build`. The rules of the core are `engine.*`, so they do not
//! overlap with the module `closing`, and the full application has no finding.
//!
//! Exceptions: the core has no RPC part (its methods are whatever is not under the prefix of a
//! module). Tables are not a namespace of prefixes: a table's owner is set by its declaration
//! `table!{tier, owner, entity}` (`d03_tables`).

use super::ENGINE as CORE_MODULE;
use super::{Check, Finding, Mode, finding};
use crate::app::AppBuilder;
use crate::platform::manifest::Manifest;

/// Overlapping namespaces are an error of `build`.
pub(crate) const MODE: Mode = Mode::Error;

/// The prefixes of one kind that a manifest declares besides its code.
fn declared(m: &Manifest, kind: Kind) -> Vec<&str> {
    let extra: &[String] = match kind {
        Kind::Rpc => &m.rpc_prefixes,
        Kind::Rules => &m.rule_prefixes,
        Kind::Policy => &m.policy_sections,
    };
    let mut out: Vec<&str> = Vec::new();
    for p in m
        .areas
        .iter()
        .map(|(c, _)| c.as_str())
        .chain(extra.iter().map(String::as_str))
    {
        if p != m.code && !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

#[derive(Clone, Copy)]
enum Kind {
    Rpc,
    Rules,
    Policy,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::Rpc => "методи RPC",
            Kind::Rules => "правила",
            Kind::Policy => "облікова політика",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Kind::Rpc => "rpc",
            Kind::Rules => "rule",
            Kind::Policy => "policy",
        }
    }
}

pub(crate) fn check(b: &AppBuilder, out: &mut Vec<Finding>) {
    for (i, a) in b.manifests.iter().enumerate() {
        for kind in [Kind::Rpc, Kind::Rules, Kind::Policy] {
            if matches!(kind, Kind::Rpc) && a.code == CORE_MODULE {
                continue;
            }
            for p in declared(a, kind) {
                let other = b.manifests.iter().enumerate().find(|(j, o)| {
                    o.code != a.code
                        && (o.code == p
                            || (*j < i
                                && !(matches!(kind, Kind::Rpc) && o.code == CORE_MODULE)
                                && declared(o, kind).contains(&p)))
                });
                if let Some((_, o)) = other {
                    out.push(finding(
                        Check::D04,
                        MODE,
                        a.code,
                        format!("{}:{p}", kind.key()),
                        format!(
                            "префікс «{p}» ({}) уже належить модулю «{}»",
                            kind.label(),
                            o.code
                        ),
                    ));
                }
            }
        }
    }
}
