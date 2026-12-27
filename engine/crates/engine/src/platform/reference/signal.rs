//! The signal «Довідкові дані не завантажено»: a database without the reference data sets that the
//! program declares (no pack next to the program, or a pack the program rejected) has empty
//! classifiers (КВЕД, ДПІ, countries, КЗЕП), and the codes are not checked against them. The
//! «Потребує уваги» panel on «Головне» names the sets that are not in the database and links to
//! «Адміністрування → Довідкові дані».
//!
//! This is not an accounting rule: it counts what the database lacks, not a duty of the accountant
//! (a document's warning about it is raised where the code is checked).

use crate::error::{Error, Result};
use crate::platform::access::{Perm, ProcAction};
use crate::platform::api::target::{Settings, Target};
use crate::platform::closing::Severity;
use crate::platform::meta::sections::Section;
use crate::review::{ReviewCtx, SignalMeta, SignalScope, SignalSource, SignalValue};

/// The code of the signal.
pub const REFERENCE_DATA_MISSING: &str = "engine.reference_data_missing";

/// Its position on «Головне»: after the signals about the work of the accounting areas.
const ORDER: u32 = 90;

/// Who sees it: whoever may open «Довідкові дані».
const SUBJECTS: &[Perm] = &[Perm::processor("admin.referenceData", ProcAction::View)];

/// The signal «Довідкові дані не завантажено».
pub struct ReferenceDataMissing;

impl SignalSource for ReferenceDataMissing {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            REFERENCE_DATA_MISSING,
            "Довідкові дані не завантажено",
            "Набори довідкових даних (класифікатори КВЕД, ДПІ, країн, КЗЕП, реквізити \
             казначейства), яких немає в базі: без них не заповнити код ДПІ у звітності, КВЕД, \
             країну нерезидента, а коди за ними не перевіряються. Пакет довідкових даних \
             постачається разом із програмою",
            SUBJECTS,
        )
        .task("Завантажити довідкові дані")
        .place(Section::Main, ORDER)
        .today()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, _scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let base = super::apply::base_sets(read.conn())?;
        let missing: Vec<&str> = read
            .app()
            .reference_sets()
            .iter()
            .filter(|(def, _)| !base.contains_key(def.code))
            .map(|(def, _)| def.label)
            .collect();
        let count = u32::try_from(missing.len()).map_err(Error::internal)?;
        let text = if missing.is_empty() {
            String::new()
        } else if base.is_empty() {
            // Not a single set in the database: no pack was ever applied.
            "Довідкові дані не завантажено: довідники КВЕД, ДПІ, країн, КЗЕП порожні".to_string()
        } else {
            format!("Не завантажено: {}", missing.join(", "))
        };
        Ok(SignalValue::new(
            count,
            text,
            Severity::Warning,
            Target::Settings(Settings::ReferenceData),
        ))
    }
}
