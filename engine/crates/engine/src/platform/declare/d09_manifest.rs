//! D09: the manifest is complete. It gives the version of the module, every area holds something (a
//! method under its prefix or a section of its code), and every point it `requires` has a
//! contribution. Violations are errors of `build`.

use super::{Check, Finding, Mode, finding};
use crate::app::AppBuilder;

/// An incomplete manifest: an error of `build`.
pub(crate) const MODE: Mode = Mode::Error;

pub(crate) fn check(b: &AppBuilder, out: &mut Vec<Finding>) {
    for m in &b.manifests {
        if m.version.is_none() {
            out.push(finding(
                Check::D09,
                MODE,
                m.code,
                "manifest:version".to_string(),
                "маніфест не задає версії модуля (`version`)".to_string(),
            ));
        }
        for (area, _) in &m.areas {
            let has_method = b.rpc.iter().any(|r| {
                r.ext().module == m.code
                    && super::spaces::prefix_of(r.name()) == Some(area.as_str())
            });
            if !has_method && !b.sections.contains_key(area) {
                out.push(finding(
                    Check::D09,
                    MODE,
                    m.code,
                    format!("area:{area}"),
                    format!("область «{area}» нічого не містить"),
                ));
            }
        }
        // A service the module cannot work without (`requires`): `App::service` is never an error
        // in the module, so the build without its contribution fails.
        for p in m.requires.iter().filter(|p| !b.has_contribution(p.key)) {
            out.push(finding(
                Check::D09,
                MODE,
                m.code,
                format!("requires:{}", p.name),
                format!(
                    "маніфест вимагає точку «{}» (`{}`), але жоден модуль застосунку її не вносить",
                    p.name, p.type_name
                ),
            ));
        }
    }
}
