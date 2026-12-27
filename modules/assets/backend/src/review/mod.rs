//! The module's part of «Потребує уваги» on the page «ОЗ і НМА»: two signals and the setting of the
//! first one.
//!
//! * **«Не введено в експлуатацію»** ([`NotCommissioned`]): the objects on 152, 153, 154 that wait
//!   for commissioning longer than the setting [`NOT_COMMISSIONED_DAYS`], with their balance. The
//!   rule is [`crate::queries::capital_waiting`], the same one that the filter of «Відомість
//!   необоротних активів» (opened by the tile) uses. Tone `INFO`: no law sets a term.
//! * **«Зауваження до амортизації»** ([`DepreciationRemarks`]): the warnings and errors of the
//!   depreciation preview of the working period ([`depreciation_preview`], the same calculation as
//!   the closing step), without the reminders about capital investments
//!   (`capital_not_commissioned`: «Не введено в експлуатацію» counts them, with its own threshold)
//!   and without the summary of the month. It is heavy, because the preview calculates every
//!   object.
//!
//! The signals only read: they change no entry, balance or closing step.

use engine::access::{Perm, ProcAction};
use engine::closing::Severity;
use engine::norms::NormGroup;
use engine::platform::api::target::Target;
use engine::prelude::*;
use engine::review::{ReviewCtx, SignalMeta, SignalScope, SignalSource, SignalValue};
use engine::sections::Section;
use engine::settings::{Setting, SettingDef, about, bounds};
use kernel::Days;
use serde_json::json;

use crate::queries::capital_waiting::waiting;
use crate::queries::depreciation_preview::depreciation_preview;
use crate::reports::asset_list::ASSET_LIST;
use crate::sections::DEPRECIATION_PREVIEW;

/// The program setting: after how many days on 152, 153, 154 «Не введено в експлуатацію» shows an
/// object that is not commissioned. No law gives the number. Depreciation starts from the month
/// after the object became fit for use (НП(С)БО 7 п. 29; for an intangible asset, after the month
/// it was put into economic use, НП(С)БО 8 п. 29), so a month is the natural limit. Assembling a
/// line may take longer, and the accountant changes the setting.
pub const NOT_COMMISSIONED_DAYS: Setting<Days> = Setting::days(
    about(
        "assets.not_commissioned_days",
        "Не введено в експлуатацію: днів на капітальних інвестиціях",
        "Понад скільки днів від першого дебету субрахунку 152, 153 чи 154 об'єкт, не введений в експлуатацію, з'являється в показнику «Не введено в експлуатацію» розділу «ОЗ і НМА» і у відборі «Лише не введені в експлуатацію довше, ніж задано в налаштуваннях» відомості необоротних активів",
    ),
    30,
    bounds(1, 3650),
)
.group(NormGroup::Assets);

/// The code of «Не введено в експлуатацію».
pub const NOT_COMMISSIONED: &str = "assets.not_commissioned";
/// The code of «Зауваження до амортизації».
pub const DEPRECIATION_REMARKS: &str = "assets.depreciation_remarks";

/// The reminder of the capital investments of the preview: О-1 counts them, with its threshold.
const CAPITAL_REMINDER: crate::rules::notices::AssetsNotice =
    crate::rules::notices::AssetsNotice::CapitalNotCommissioned;

/// «Не введено в експлуатацію» (О-1).
struct NotCommissioned;

impl SignalSource for NotCommissioned {
    fn meta(&self) -> SignalMeta {
        const SUBJECTS: &[Perm] = &[Perm::report(ASSET_LIST)];
        SignalMeta::new(
            NOT_COMMISSIONED,
            "Не введено в експлуатацію",
            "Об'єкти на субрахунках 152, 153, 154, не введені в експлуатацію довше, ніж задано \
             в налаштуваннях програми (типово 30 днів від першого дебету субрахунку). Амортизацію \
             основного засобу нараховують з місяця, наступного за місяцем, у якому він став \
             придатним для корисного використання (НП(С)БО 7 п. 29), нематеріального активу — \
             з місяця, наступного за місяцем, у якому його уведено в господарський оборот \
             (НП(С)БО 8 п. 29); малоцінні необоротні матеріальні активи можуть амортизуватися \
             вже в першому місяці використання (НП(С)БО 7 п. 27). Будівництво на 151 не \
             рахується: для готової придбаної будівлі оберіть у картці рахунок капітальних \
             інвестицій 152, інакше показник її не побачить",
            SUBJECTS,
        )
        .task("Ввести об'єкти в експлуатацію")
        .place(Section::Assets, 20)
        .visible(engine::assets::applies())
        .today()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let days = NOT_COMMISSIONED_DAYS.get(&read)?;
        let objects = waiting(&read, &scope.org, scope.today, days)?;
        // saturate: a count beyond u32 is shown as its maximum
        let count = u32::try_from(objects.len()).unwrap_or(u32::MAX);
        let amount: Amount = objects.iter().map(|w| w.amount).sum();
        let oldest = objects.first().map(|w| w.since);
        let text = match oldest {
            Some(d) => format!(
                "Понад {} днів на субрахунках 152–154, найдавніше — з {}",
                days.get(),
                kernel::format_date_ua(d)
            ),
            None => String::new(),
        };
        let target = Target::Report {
            code: ASSET_LIST.to_string(),
            params: Some(
                [
                    ("date".to_string(), json!(scope.today)),
                    ("notCommissionedOnly".to_string(), json!(true)),
                ]
                .into(),
            ),
            run: true,
        };
        let mut v = SignalValue::new(count, text, Severity::Info, target);
        if let Some(d) = oldest {
            v = v.date(d).amount(amount);
        }
        Ok(v)
    }
}

/// «Зауваження до амортизації» (О-2).
struct DepreciationRemarks;

impl SignalSource for DepreciationRemarks {
    fn meta(&self) -> SignalMeta {
        const SUBJECTS: &[Perm] = &[Perm::processor(DEPRECIATION_PREVIEW, ProcAction::View)];
        SignalMeta::new(
            DEPRECIATION_REMARKS,
            "Зауваження до амортизації",
            "Помилки й попередження попереднього перегляду амортизації робочого місяця — ті самі, \
             що покаже крок закриття «Нарахування амортизації»: картка заповнена не \
             повністю, податковий строк менший за мінімальний, немає виробітку для виробничого \
             методу, знос у вступних залишках відрізняється від планового тощо. Капітальні \
             інвестиції, не введені в експлуатацію, рахує показник «Не введено в експлуатацію»",
            SUBJECTS,
        )
        .task("Переглянути зауваження до амортизації")
        .place(Section::Assets, 30)
        .visible(engine::assets::applies())
        .heavy()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let month = depreciation_preview(&read, &scope.org, Period::of(scope.from))?;
        let remarks: Vec<_> = month
            .diagnostics
            .iter()
            .filter(|d| {
                d.severity() != Severity::Info
                    && d.code() != engine::notice::NoticeCatalog::code(CAPITAL_REMINDER)
            })
            .collect();
        let errors = remarks
            .iter()
            .filter(|d| d.severity() == Severity::Error)
            .count();
        // saturate: a count beyond u32 is shown as its maximum
        let count = u32::try_from(remarks.len()).unwrap_or(u32::MAX);
        let warnings = remarks.len() - errors;
        let text = match remarks.as_slice() {
            [] => String::new(),
            [one] => one.message.clone(),
            _ if errors == 0 => format!("Попереджень — {warnings}"),
            _ if warnings == 0 => format!("Амортизацію не нараховано — {errors}"),
            _ => format!("Амортизацію не нараховано — {errors}, попереджень — {warnings}"),
        };
        // The tone is «needs an action»: these are remarks on the month the accountant is closing,
        // not a legal deadline that has passed; the errors stop the closing step.
        let severity = if count == 0 {
            Severity::Info
        } else {
            Severity::Warning
        };
        Ok(SignalValue::new(
            count,
            text,
            severity,
            Target::Processor {
                code: DEPRECIATION_PREVIEW.to_string(),
                period: None,
            },
        ))
    }
}

/// The declarations of the settings of the signals.
pub const SETTING_DEFS: &[SettingDef] = &[NOT_COMMISSIONED_DAYS.def()];

/// Registers the signals and their setting.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.settings(SETTING_DEFS);
    m.signals(NotCommissioned);
    m.signals(DepreciationRemarks);
}
