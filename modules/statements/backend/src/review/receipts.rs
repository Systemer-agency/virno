//! The signal «Вивантажено без квитанції» of «Звітність» (with the threshold below): the regulated
//! reports whose XML was exported more than [`RECEIPT_WAIT_DAYS`] days ago (a setting) and whose
//! receipt — «прийнято» or «не прийнято» — is not marked in the journal of submissions. The program
//! files nothing itself: an exported file is not a filed one, and until the receipt is marked
//! nobody knows whether the report was filed (a declaration sent electronically counts as accepted
//! with the receipt of its acceptance, пп. 49.9.1 ПКУ; the original is the document «прийнято
//! (зареєстровано), про що автору надійшла друга квитанція про прийняття», наказ Мінфіну № 557
//! розд. II п. 12; after a refusal the declaration is filed again, пп. 49.12.1 ПКУ), and the
//! numbering of the next document does not know whether it counts either.
//!
//! The signal counts what the journal says is waiting for a receipt
//! (`regforms::filing::FilingBook::waiting_for_receipt`): the main file of each package exported
//! and not marked (a package is marked as a whole) whose report is not filed by another fact (a
//! declaration marked filed in its document waits for nothing), by the date of its filling
//! (`D_FILL`, the business date of the export). Only the tax invoices and the adjustments are left
//! out ([`regforms::FormPackage::monthly_batch`]): the VAT module follows their registration in
//! ЄРПН, not a receipt in this journal. The other forms made for a document (the clarifying VAT
//! calculation J0217026, п. 50.1 ПКУ; the hiring notice J3001005, постанова КМУ № 413) are filed on
//! their own and wait for their receipt like a declaration, so they count. The right to one form
//! does not open another: only the packages whose main form the caller may view.
//!
//! The signal lives in this module, not in the crate `regforms`: a reporting form reads no setting
//! of the program (`settings-scope`), and the signal is a reminder of the display, not a form. The
//! journal and the registry of the forms are read through the public API of `regforms`; the module
//! gathers the point [`regforms::RegForms`]. The module does not require `regforms`: a build
//! without it has no journal and no right of its screen, so the signal is counted only with that
//! point (`SignalMeta::with_point`).

use engine::Severity;
use engine::access::{Perm, ProcAction};
use engine::norms::NormGroup;
use engine::platform::api::target::Target;
use engine::review::{ReviewCtx, SignalMeta, SignalScope, SignalSource, SignalValue};
use engine::sections::Section;
use engine::settings::{Setting, SettingDef, about, bounds};
use engine::{Error, ModuleBuilder, Result};
use kernel::Days;

use regforms::journal::{self, Filter, Submission};

/// The code of the signal.
pub const EXPORTED_WITHOUT_RECEIPT: &str = "statements.exported_without_receipt";

/// How many days after the export a report without a marked receipt is not counted yet. Наказ
/// Мінфіну № 557 розд. II: the first receipt comes within two hours of the receipt of the document,
/// otherwise within the first two hours of the next operating day (п. 8), and the second one «не
/// пізніше наступного робочого дня з моменту формування першої квитанції» (п. 9). For an export on
/// a Friday, the second receipt arrives by Tuesday at the latest, and with the default 3 the report
/// enters the signal on that Tuesday (4 days > 3). The default and the bounds are a setting of the
/// program (the catalog of the signals); the outer limit is the refusal of a declaration sent
/// electronically within five working days (пп. 49.11.1 ПКУ), which the bounds 1–30 cover.
pub const RECEIPT_WAIT_DAYS: Setting<Days> = Setting::days(
    about(
        "statements.receipt_wait_days",
        "Чекати квитанцію після вивантаження, днів",
        "Скільки днів після вивантаження XML регламентований звіт без відмітки квитанції ще не потрапляє в показник «Вивантажено без квитанції» розділу «Звітність»: першу квитанцію ДПС надсилає протягом двох годин, а другу, про прийняття, — не пізніше наступного робочого дня після першої (наказ Мінфіну № 557 розд. II п. 8, 9); три дні — запас на вихідні",
    ),
    3,
    bounds(1, 30),
)
.group(NormGroup::General);

/// Declarations of the module's settings.
pub const SETTING_DEFS: &[SettingDef] = &[RECEIPT_WAIT_DAYS.def()];

/// Who sees it: those with access to the screen of all the forms in «Звітність»; each package
/// additionally requires the right to view its main form.
const SUBJECTS: &[Perm] = &[Perm::processor(
    regforms::ALL_FORMS_SCREEN,
    ProcAction::View,
)];

/// How many packages the text names one by one; for more, it gives the count and the oldest one.
const NAMED: usize = 3;

/// A package in a text: «Податкова декларація з податку на додану вартість за жовтень 2026,
/// вивантажено 05.11.2026».
fn named(s: &Submission) -> String {
    format!(
        "{} за {}, вивантажено {}",
        s.title,
        s.period_label,
        s.d_fill.format("%d.%m.%Y")
    )
}

/// The text of the packages `waiting`, the oldest first.
fn text(waiting: &[Submission]) -> String {
    match waiting.first() {
        None => String::new(),
        Some(oldest) if waiting.len() > NAMED => format!(
            "{} без квитанції, найдавніший — {}",
            kernel::words::counted(waiting.len(), ["звіт", "звіти", "звітів"]),
            named(oldest)
        ),
        Some(_) => waiting.iter().map(named).collect::<Vec<_>>().join("; "),
    }
}

/// «Вивантажено без квитанції» (Зв-2).
struct ExportedWithoutReceipt;

impl SignalSource for ExportedWithoutReceipt {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            EXPORTED_WITHOUT_RECEIPT,
            "Вивантажено без квитанції",
            "Регламентовані звіти, XML яких вивантажено, а квитанцію — «прийнято» чи «не \
             прийнято» — у журналі подань не відмічено довше, ніж каже налаштування «Чекати \
             квитанцію після вивантаження, днів». Рахуються й уточнюючі розрахунки та \
             повідомлення про прийняття працівника; податкових накладних і розрахунків \
             коригування тут немає — їхню реєстрацію показує розділ «ПДВ». Програма звітів не \
             подає: поки квитанцію не відмічено, невідомо, чи звіт подано",
            SUBJECTS,
        )
        .task("Отримати квитанції до звітів")
        .place(Section::Reporting, 40)
        .today()
        // The journal and the screen of all the forms are of `regforms`, which the module only
        // gathers: without it in the build there is no signal.
        .with_point::<regforms::RegForms>()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let wait = RECEIPT_WAIT_DAYS.get(&read)?.get();
        let filter = Filter {
            org: Some(scope.org),
            main_only: true,
            ..Filter::default()
        };
        // A report marked filed (in its declaration document or in the calendar) no longer waits
        // for a receipt of its file: the journal holds the filing state.
        let waiting_ids = regforms::filing::book(&read, &scope.org)?.waiting_for_receipt();
        let mut waiting: Vec<Submission> = journal::list(&read, &filter)?
            .into_iter()
            .filter(|s| waiting_ids.contains(&s.id))
            // The tax invoices and the adjustments: their registration in ЄРПН is the VAT module's,
            // not a receipt of this journal.
            .filter(|s| {
                !regforms::registry::find(&read, &s.package_form)
                    .is_some_and(|f| f.package.monthly_batch)
            })
            .filter(|s| (scope.today - s.d_fill).num_days() > wait)
            .filter(|s| {
                scope.caller_can(&regforms::access::perm(
                    &s.package_form,
                    regforms::access::VIEW,
                ))
            })
            .collect();
        waiting.sort_by(|a, b| a.d_fill.cmp(&b.d_fill).then_with(|| a.form.cmp(&b.form)));
        let count = u32::try_from(waiting.len()).map_err(Error::internal)?;
        // For one report, the target is its package (with the period when it is a month, because
        // the target names only a month), where its journal and the receipt mark are; for more, the
        // screen of all the forms.
        let target = match waiting.as_slice() {
            [one] => Target::Regform {
                form: one.package_form.clone(),
                period: (one.period.kind() == kernel::TaxPeriodKind::Month)
                    .then(|| one.period.end()),
                state: None,
                document: None,
            },
            _ => Target::Processor {
                code: regforms::ALL_FORMS_SCREEN.to_string(),
                period: None,
            },
        };
        let mut v = SignalValue::new(count, text(&waiting), Severity::Warning, target);
        if let Some(oldest) = waiting.first() {
            v = v.date(oldest.d_fill);
        }
        Ok(v)
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.settings(SETTING_DEFS);
    m.signals(ExportedWithoutReceipt);
}
