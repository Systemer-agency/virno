//! The signals «Потребує уваги» of the VAT (plan «Робоче місце ділянки», ПДВ-1 – ПДВ-3): what waits
//! for the work of the area, with no separate rule over the books.
//!
//! * **«ПН і РК не зареєстровано»** — the group of the deadlines of the source
//!   `vat.registration_deadlines` (the same lines as the panel and «Строки реєстрації»), without
//!   the suspended ones; in «ПДВ» and, second place, in «Продаж». ПКУ п. 201.10, п. 89 підрозд. 2
//!   розд. XX.
//! * **«Реєстрацію зупинено»** — the documents whose registration ДПС suspended (п. 201.16 ПКУ):
//!   for the time of the suspension no penalty for the late registration is charged (п. 120-1.1
//!   ПКУ); the work is the explanation and the copies of the documents, within the term that
//!   follows the date of drawing up (Порядок, затв. наказом Мінфіну від 12.12.2019 № 520, п. 6; the
//!   norm `vat.suspension_explanation_days`) — a warning with that day, an error after it.
//! * **«Вхідні ПН не підтверджені обліковими даними»** (the state of the document) — posted
//!   incoming tax invoices whose credit no first event of the buyer covers yet (п. 198.2 ПКУ), with
//!   the last day of the right to the credit (п. 198.6 ПКУ).
//! * **«Вхідні ПН чекають реєстрації в ЄРПН»** — posted incoming tax invoices that give no credit
//!   because they are not registered (п. 198.6 ПКУ): within the supplier's term it is information,
//!   after it a warning, and an error once the right to the credit is lost. The error asks the
//!   accountant for a decision and stops nothing: the closing of a month only warns of it.
//!
//! * **«ПН не складено»** («Продаж») — the first event of the sales of a contract (a shipment or a
//!   payment to a VAT payer) no tax invoice covers: the figures of the rule
//!   `vat.invoices_cover_first_event` counted live, on today, for the months whose tax invoices can
//!   still be registered (`vat.reg_max_days`); the registration deadline of the earliest uncovered
//!   event (п. 201.10, п. 89 підрозд. 2 розд. XX ПКУ) — a warning within the horizon, an error
//!   after it; the amount — the VAT of the uncovered part.
//! * **«Надходження без вхідної ПН»** («Закупівля») — the first events of the purchases from a VAT
//!   payer no registered incoming tax invoice covers after the supplier's deadline of registration,
//!   within the right to the application with a complaint (п. 201.10 ПКУ): the rows «Заява зі
//!   скаргою (Д6)» offers (`complaint::uncovered_purchases`), before the deadline the tax invoice
//!   may lawfully not be there yet.
//!
//! * **«Декларація з ПДВ не збігається з обліком»** — the findings of the rule
//!   `vat.declaration_matches_ledger` for the working month: the liabilities or the credit of the
//!   return differ from the turnovers of 641 (ПДВ). The mismatch is a warning, the return is
//!   exported only on the accountant's confirmation, and its state is here until the books or the
//!   return are fixed.
//!
//! A ФОП or a legal entity not paying VAT sees none of them (`vatPayer`): the section «ПДВ» is
//! hidden for it, and the group in «Продаж» says so itself.

use engine::Severity;
use engine::access::{DocAction, Perm, ProcAction};
use engine::platform::api::target::Target;
use engine::prelude::*;
use engine::review::{
    Deadline, DeadlineSignal, ReviewCtx, SignalMeta, SignalScope, SignalSource, SignalValue,
};
use engine::sections::Section;
use engine::typed::{AnyDocRef, Kind};

use crate::invoices::documents::IncomingTaxInvoice;
use crate::invoices::documents::incoming_tax_invoice::{
    Term, UNCONFIRMED_MARK, final_credit_day, unconfirmed_vat, waiting,
};
use crate::invoices::registers::erpn::ErpnStatus;
use crate::model::norms::{EXPLANATION_DAYS, MAX_DAYS};
use crate::vat_return::documents::complaint::{Complaint, uncovered_purchases};

/// The code of the group «ПН і РК не зареєстровано».
pub const UNREGISTERED: &str = "vat.unregistered_invoices";
/// The code of the signal «Реєстрацію зупинено».
pub const SUSPENDED: &str = "vat.registration_suspended";
/// The code of the signal «Вхідні ПН не підтверджені обліковими даними».
pub const UNCONFIRMED: &str = "vat.unconfirmed_incoming_invoices";
/// The code of the signal «Вхідні ПН чекають реєстрації в ЄРПН».
pub const AWAITING: &str = "vat.incoming_awaiting_registration";

/// The code of the signal «ПН не складено».
pub const NOT_DRAWN_UP: &str = "vat.first_event_without_invoice";
/// The code of the signal «Надходження без вхідної ПН».
pub const PURCHASES_WITHOUT_INVOICE: &str = "vat.purchases_without_invoice";
/// The code of the signal «Декларація з ПДВ не збігається з обліком».
pub const DECLARATION_MISMATCH: &str = "vat.declaration_mismatch";

/// The report the rule `vat.declaration_matches_ledger` leads to: the lines of the return.
const DECLARATION_LINES: &str = "vat.declaration_lines";
/// Who sees «Декларація з ПДВ не збігається з обліком»: whoever may read the lines of the return.
const DECLARATION_SUBJECTS: &[Perm] = &[Perm::report(DECLARATION_LINES)];

/// The report of the control ratios: where «ПН не складено» leads and who sees it.
const CONTROL_REPORT: &str = "vat.control";
const CONTROL_SUBJECTS: &[Perm] = &[Perm::report(CONTROL_REPORT)];

/// Who sees «Надходження без вхідної ПН»: whoever may draw up the application with a complaint it
/// leads to.
const COMPLAINT_SUBJECTS: &[Perm] = &[Perm::document::<Complaint>(DocAction::Create)];

/// The processor «Строки реєстрації»: where the registration signals lead and who sees them.
const DEADLINES_SCREEN: &str = "vat.deadline.list";

/// Who sees the signals of the registration: the screen «Строки реєстрації», as the source.
const DEADLINES_SUBJECTS: &[Perm] = &[Perm::processor(DEADLINES_SCREEN, ProcAction::View)];

/// Who sees «Вхідні ПН не підтверджені обліковими даними»: whoever reads the incoming tax invoices.
const INCOMING_SUBJECTS: &[Perm] = &[Perm::document::<IncomingTaxInvoice>(DocAction::Read)];

/// The screen «Строки реєстрації».
fn deadlines_screen() -> Target {
    Target::Processor {
        code: DEADLINES_SCREEN.to_string(),
        period: None,
    }
}

/// The organization pays VAT: the condition of every signal of the area.
fn vat_payer() -> Visibility {
    Visibility::flag(engine::ProfileFlag::VatPayer)
}

/// A line of the source that waits for the registration (not the suspended ones).
fn waits_for_registration(d: &Deadline) -> bool {
    d.fields()["status"] != ErpnStatus::Suspended.code()
}

/// The group «ПН і РК не зареєстровано» of the source `vat.registration_deadlines`.
fn unregistered() -> DeadlineSignal {
    DeadlineSignal::new(
        UNREGISTERED,
        "ПН і РК не зареєстровано",
        "Податкові накладні й розрахунки коригування, які ще не зареєстровано в ЄРПН, зі строком \
         реєстрації, що минув або настане в горизонті панелі; прострочені — окремим числом. \
         Документи, реєстрацію яких зупинено, — окремим показником",
        super::CODE,
        deadlines_screen(),
    )
    .task("Зареєструвати ПН і РК")
    .place(Section::Vat, 20)
    .place(Section::Sales, 40)
    .visible(vat_payer())
    .filter(waits_for_registration)
}

/// «Реєстрацію зупинено»: the documents in the state `SUSPENDED`, with the last day of the
/// explanations, counted in calendar days from the date they are drawn up (Порядок, затв. наказом
/// Мінфіну від 12.12.2019 № 520, п. 6, the norm `vat.suspension_explanation_days`). After it the
/// right to explain is lost and the document will not be registered: an error.
struct RegistrationSuspended;

impl SignalSource for RegistrationSuspended {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            SUSPENDED,
            "Реєстрацію зупинено",
            "Податкові накладні й розрахунки коригування, реєстрацію яких у ЄРПН зупинено. \
             Пояснення й копії документів можна подати протягом строку, що настає за датою \
             складання (Порядок, затверджений наказом Мінфіну від 12.12.2019 № 520, п. 6): дата — \
             найближчий останній день, після нього — помилка. На час зупинення штраф за несвоєчасну реєстрацію не нараховується \
             (ПКУ п. 120-1.1)",
            DEADLINES_SUBJECTS,
        )
        .task("Подати пояснення до зупинених ПН")
        .place(Section::Vat, 30)
        .visible(vat_payer())
        .today()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let mut count = 0u32;
        let mut vat = Amount::ZERO;
        // The last days of the explanations: those passed and those to come.
        let (mut passed, mut ahead) = (Vec::new(), Vec::new());
        for (line, _) in super::open_lines(ctx, &scope.org, scope.today)? {
            if line.status != ErpnStatus::Suspended {
                continue;
            }
            count += 1;
            vat += line.vat;
            if let Some(days) = EXPLANATION_DAYS.on(&read, line.date)? {
                let last = kernel::dates::add_days(line.date, days.get());
                if last < scope.today {
                    passed.push(last);
                } else {
                    ahead.push(last);
                }
            }
        }
        passed.sort();
        ahead.sort();
        // saturate: a line count is shown as is; it cannot exceed u32::MAX
        let n_passed = u32::try_from(passed.len()).unwrap_or(u32::MAX);
        let (text, severity, date) = match (passed.first(), ahead.first()) {
            (Some(d), _) => (
                format!(
                    "Строк пояснень минув — {n_passed}, найдавніший — {}",
                    kernel::format_date_ua(*d)
                ),
                Severity::Error,
                Some(*d),
            ),
            (None, Some(d)) => (
                format!(
                    "Пояснення й копії документів до ДПС — до {}",
                    kernel::format_date_ua(*d)
                ),
                Severity::Warning,
                Some(*d),
            ),
            (None, None) if count > 0 => (
                "Подайте пояснення й копії документів до ДПС".to_string(),
                Severity::Warning,
                None,
            ),
            (None, None) => (String::new(), Severity::Warning, None),
        };
        let mut v = SignalValue::new(count, text, severity, deadlines_screen());
        if count > 0 {
            v = v.amount(vat).overdue(n_passed);
        }
        if let Some(d) = date {
            v = v.date(d);
        }
        Ok(v)
    }
}

/// «Вхідні ПН не підтверджені обліковими даними»: posted incoming tax invoices up to today with a
/// part of the credit that no first event covers yet, with the last day of the right to the credit:
/// 365 calendar days from the date they are drawn up plus the days of a suspension of the
/// registration (п. 198.6 абз. 4, 7 ПКУ), by the function of the rule
/// `vat.credit_only_registered_in_term` ([`final_credit_day`]). The date is the nearest loss, with
/// a warning within the horizon of the panel; the invoices whose right is lost are counted
/// separately.
struct UnconfirmedIncoming;

impl SignalSource for UnconfirmedIncoming {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            UNCONFIRMED,
            "Вхідні ПН не підтверджені обліковими даними",
            "Проведені вхідні податкові накладні, частину податкового кредиту з яких ще не \
             підтверджено обліковими даними: немає оплати чи надходження. Сума — ПДВ \
             непідтвердженої частини (ПКУ п. 198.2). Дата — найближчий останній день права на \
             податковий кредит: строк з дати складення ПН і дні зупинення реєстрації \
             (ПКУ п. 198.6); у горизонті панелі — попередження, ПН, право за якими \
             втрачено, — окремим числом",
            INCOMING_SUBJECTS,
        )
        .task("Підтвердити вхідні ПН обліковими даними")
        .place(Section::Vat, 40)
        .visible(vat_payer())
        .today()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        // These are the marked invoices of the organization up to today (O(the unconfirmed); the
        // posting and the credit calculator set the mark).
        let mut docs = Vec::new();
        for id in engine::marks::marked(&read, &UNCONFIRMED_MARK, &scope.org)? {
            if let Some(d) = read.document_opt(&id)?
                && d.date <= scope.today
            {
                docs.push(d);
            }
        }
        let mut count = 0u32;
        let mut lost = 0u32;
        let mut vat = Amount::ZERO;
        // The last days of the right: those to come and those passed.
        let (mut ahead, mut passed) = (Vec::new(), Vec::new());
        for d in &docs {
            if let Some(v) = unconfirmed_vat(&read, d)? {
                count += 1;
                vat += v;
                let last = final_credit_day(&read, d)?;
                if last < scope.today {
                    lost += 1;
                    passed.push(last);
                } else {
                    ahead.push(last);
                }
            }
        }
        ahead.sort();
        passed.sort();
        let horizon = kernel::dates::add_days(scope.today, scope.horizon_days);
        let (text, severity) = match (lost, ahead.first()) {
            (0, None) => (String::new(), Severity::Info),
            (0, Some(d)) => (
                format!(
                    "Податковий кредит буде відображено після реєстрації надходження або оплати, \
                     право на нього — до {}",
                    kernel::format_date_ua(*d)
                ),
                if *d <= horizon {
                    Severity::Warning
                } else {
                    Severity::Info
                },
            ),
            (n, None) => (
                format!("Право на податковий кредит втрачено — {n} (ПКУ п. 198.6)"),
                Severity::Warning,
            ),
            // The date of the tile is the nearest loss ahead, and the text names it too.
            (n, Some(d)) => (
                format!(
                    "Право на податковий кредит втрачено — {n} (ПКУ п. 198.6); за рештою — до {}",
                    kernel::format_date_ua(*d)
                ),
                Severity::Warning,
            ),
        };
        let mut v = SignalValue::new(
            count,
            text,
            severity,
            Target::journal(Some(crate::invoices::documents::INCOMING.to_string())),
        );
        if count > 0 {
            v = v.amount(vat).overdue(lost);
        }
        // This is the nearest loss of the right or, when every one is lost, the oldest loss.
        if let Some(d) = ahead.first().or(passed.first()) {
            v = v.date(*d);
        }
        Ok(v)
    }
}

/// «Вхідні ПН чекають реєстрації в ЄРПН»: the posted invoices of suppliers without a credit, with
/// the terms the VAT control of the closing judges them by ([`waiting`]).
struct IncomingAwaiting;

impl SignalSource for IncomingAwaiting {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            AWAITING,
            "Вхідні ПН чекають реєстрації в ЄРПН",
            "Проведені вхідні податкові накладні, які постачальник ще не зареєстрував або \
             реєстрацію яких зупинено чи в ній відмовлено: податкового кредиту за ними немає, ПДВ \
             залишається на рахунку 644 (ПКУ п. 198.6). Сума — ПДВ. Дата — найближчий останній день \
             права на податковий кредит. Після строку реєстрації — попередження, а коли право \
             втрачено — помилка: внесіть дату реєстрації або спишіть ПДВ; такі накладні — окремим \
             числом",
            INCOMING_SUBJECTS,
        )
        .task("Перевірити реєстрацію вхідних ПН")
        .place(Section::Vat, 41)
        .visible(vat_payer())
        .today()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let list = waiting(&read, &scope.org, scope.today, scope.today)?;
        let of = |term: Term| list.iter().filter(move |w| w.term == term);
        let lost = u32::try_from(of(Term::Lost).count()).map_err(Error::internal)?;
        let late = of(Term::Overdue).count();
        let severity = if lost > 0 {
            Severity::Error
        } else if late > 0 {
            Severity::Warning
        } else {
            Severity::Info
        };
        let ahead = list
            .iter()
            .filter(|w| w.term != Term::Lost)
            .map(|w| w.last_day)
            .min();
        let text = match (lost, ahead) {
            (0, None) => String::new(),
            (0, Some(d)) => format!(
                "Право на податковий кредит — до {} (ПКУ п. 198.6)",
                kernel::format_date_ua(d)
            ),
            (n, None) => format!(
                "Право на податковий кредит втрачено — {n} (ПКУ п. 198.6): внесіть дату реєстрації або спишіть ПДВ"
            ),
            (n, Some(d)) => format!(
                "Право на податковий кредит втрачено — {n} (ПКУ п. 198.6): внесіть дату реєстрації або спишіть ПДВ; за рештою — до {}",
                kernel::format_date_ua(d)
            ),
        };
        let mut v = SignalValue::new(
            u32::try_from(list.len()).map_err(Error::internal)?,
            text,
            severity,
            Target::journal(Some(crate::invoices::documents::INCOMING.to_string())),
        );
        if !list.is_empty() {
            let vat = list.iter().fold(Amount::ZERO, |sum, w| sum + w.vat);
            v = v.amount(vat).overdue(lost);
        }
        // The nearest loss of the right or, when every one is lost, the oldest loss.
        if let Some(d) = ahead.or_else(|| list.iter().map(|w| w.last_day).min()) {
            v = v.date(d);
        }
        Ok(v)
    }
}

/// «ПН не складено»: see the module documentation.
struct NotDrawnUp;

impl SignalSource for NotDrawnUp {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            NOT_DRAWN_UP,
            "ПН не складено",
            "Договори, за якими першу подію — відвантаження чи оплату — не покрито податковими \
             накладними (ПКУ п. 187.1, 201.1), за місяці, ПН яких ще можна зареєструвати. Дата — \
             граничний строк реєстрації найдавнішої непокритої події (ПКУ п. 201.10); у горизонті \
             панелі — попередження, після строку — помилка, прострочені — окремим числом. Сума — \
             ПДВ непокритої частини",
            CONTROL_SUBJECTS,
        )
        .task("Скласти ПН")
        .place(Section::Sales, 45)
        .visible(vat_payer())
        .today()
        .heavy()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        use crate::control::rules::coverage::{first_uncovered, month_differences};
        let read = ctx.read();
        let today = scope.today;
        // These are the months that have first events and whose tax invoices can still be
        // registered (the last day of the registration is `vat.reg_max_days` from the date of the
        // tax invoice, п. 192.1 ПКУ).
        let since = match MAX_DAYS.on(&read, today)? {
            Some(n) => kernel::Period::of(kernel::dates::add_days(today, -n.get())).first_day(),
            None => Date::MIN,
        };
        let mut months = std::collections::BTreeSet::new();
        let q = MovementQuery::new(crate::invoices::queries::first_event::EVENTS, scope.org)
            .after(MomentBound::start_of_day(since))
            .through(MomentBound::end_of_day(today));
        for m in read.movements(&q)? {
            months.insert(kernel::Period::of(m.moment.date));
        }
        // Every month and contract below reads the sales of the first event through the end of its
        // month, so they are read once, through the end of the current month.
        let _sales = crate::invoices::queries::first_event::Preload::enter(
            &read,
            &scope.org,
            crate::invoices::queries::first_event::Direction::Out,
            kernel::Period::of(today).last_day(),
        )?;
        // And the control of each month reads the posted tax invoices and adjustments from the
        // start: read once too.
        let _posted = crate::control::queries::ratios::PostedHeads::enter(
            &read,
            &scope.org,
            kernel::Period::of(today).last_day(),
        )?;
        // Contract → (the earliest deadline, the VAT not covered).
        let mut by_contract: std::collections::BTreeMap<_, (Date, Amount)> = Default::default();
        for period in &months {
            for (c, diff) in month_differences(&read, &scope.org, *period)? {
                if !diff.is_positive() {
                    continue;
                }
                let (deadline, vat) =
                    first_uncovered(&read, &read, &scope.org, c.key, *period, c.issued)?
                        .required()?
                        .into_value();
                let e = by_contract.entry(c.key).or_insert((deadline, Amount::ZERO));
                e.0 = e.0.min(deadline);
                e.1 += vat;
            }
        }
        let count = u32::try_from(by_contract.len()).map_err(Error::internal)?;
        let mut overdue: Vec<Date> = Vec::new();
        let mut ahead: Vec<Date> = Vec::new();
        let mut vat = Amount::ZERO;
        for (deadline, v) in by_contract.values() {
            vat += *v;
            if *deadline < today {
                overdue.push(*deadline);
            } else {
                ahead.push(*deadline);
            }
        }
        overdue.sort();
        ahead.sort();
        let n_overdue = u32::try_from(overdue.len()).map_err(Error::internal)?;
        // saturate: with no month that has first events, nothing is counted and the report is of
        // this month
        let from = months.iter().next().map_or(today, |p| p.first_day());
        let target = Target::Report {
            code: CONTROL_REPORT.to_string(),
            params: Some(
                [
                    ("from".to_string(), serde_json::json!(from)),
                    (
                        "to".to_string(),
                        serde_json::json!(kernel::Period::of(today).last_day()),
                    ),
                ]
                .into_iter()
                .collect(),
            ),
            run: true,
        };
        let horizon = kernel::dates::add_days(today, scope.horizon_days);
        let (text, severity, date) = match (overdue.first(), ahead.first()) {
            (None, None) => (String::new(), Severity::Info, None),
            (Some(d), _) => (
                format!(
                    "Прострочено — {n_overdue}, найдавніший строк реєстрації — {}",
                    kernel::format_date_ua(*d)
                ),
                Severity::Error,
                Some(*d),
            ),
            (None, Some(d)) => (
                format!(
                    "Найближчий строк реєстрації — {}",
                    kernel::format_date_ua(*d)
                ),
                if *d <= horizon {
                    Severity::Warning
                } else {
                    Severity::Info
                },
                Some(*d),
            ),
        };
        let mut v = SignalValue::new(count, text, severity, target);
        if count > 0 {
            v = v.amount(vat).overdue(n_overdue);
        }
        if let Some(d) = date {
            v = v.date(d);
        }
        Ok(v)
    }
}

/// «Надходження без вхідної ПН»: see the module documentation.
struct PurchasesWithoutInvoice;

impl SignalSource for PurchasesWithoutInvoice {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            PURCHASES_WITHOUT_INVOICE,
            "Надходження без вхідної ПН",
            "Надходження й оплати постачальникам — платникам ПДВ, які не покриває зареєстрована \
             вхідна податкова накладна, після граничного строку її реєстрації постачальником (ПКУ \
             п. 201.10); до строку ПН законно може ще не бути. Сума — ПДВ непокритої частини, \
             дата — найдавніший строк. Право на заяву зі скаргою — 365 днів після граничного строку \
             декларації за місяць, у якому сплив строк реєстрації; документи, уже внесені в заяву, \
             не враховано",
            COMPLAINT_SUBJECTS,
        )
        .task("Отримати ПН від постачальників")
        .place(Section::Purchases, 30)
        .visible(vat_payer())
        .today()
        .heavy()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        // No application is being filled in, so every posted one claims its rows.
        let lines =
            uncovered_purchases(&read, &scope.org, scope.today, &AnyDocRef(Id::from_u128(0)))?;
        let target = Target::NewDocument {
            doc_type: Complaint::CODE.to_string(),
            based_on: None,
        };
        let count = u32::try_from(lines.len()).map_err(Error::internal)?;
        let Some(oldest) = lines.iter().map(|u| u.deadline).min() else {
            return Ok(SignalValue::new(0, "", Severity::Warning, target));
        };
        let vat: Amount = lines.iter().map(|u| u.vat).sum();
        // The earliest end of the right among the rows that have one; before 01.01.2014 the right
        // had no term.
        let right = lines.iter().filter_map(|u| u.right_until).min();
        let text = match right {
            Some(right) => format!(
                "Строк реєстрації постачальником минув {}; заява зі скаргою — до {}",
                kernel::format_date_ua(oldest),
                kernel::format_date_ua(right)
            ),
            None => format!(
                "Строк реєстрації постачальником минув {}; заява зі скаргою — без строку (п. 201.10 ПКУ до 01.01.2014)",
                kernel::format_date_ua(oldest)
            ),
        };
        Ok(SignalValue::new(count, text, Severity::Warning, target)
            .amount(vat)
            .date(oldest))
    }
}

/// «Декларація з ПДВ не збігається з обліком»: the findings of `vat.declaration_matches_ledger`
/// for the working month.
struct DeclarationMismatch;

impl SignalSource for DeclarationMismatch {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            DECLARATION_MISMATCH,
            "Декларація з ПДВ не збігається з обліком",
            "Податкові зобов'язання або податковий кредит декларації з ПДВ за робочий місяць (до \
             округлення) відрізняються від оборотів рахунку 641 (ПДВ): частину податкових \
             документів не відображено в обліку, або проводку з ПДВ зроблено без податкового \
             документа (ПКУ п. 200.1; Закон № 996-XIV ст. 11 ч. 1). Декларацію з розбіжністю \
             можна вивантажити лише з підтвердженням",
            DECLARATION_SUBJECTS,
        )
        .task("Звірити декларацію з ПДВ з обліком")
        .place(Section::Vat, 50)
        .visible(vat_payer())
        // The return of the month is rebuilt when the page opens and when the button is pressed.
        .heavy()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        // This is the return period that holds the month: a month, or the quarter of a ФОП to date.
        let read = ctx.read();
        let span = crate::vat_return::rules::span_holding(&read, &scope.org, scope.to)?;
        let findings = crate::vat_return::rules::DECLARATION_MATCHES_LEDGER_RULE.findings(
            ctx.check(),
            &scope.org,
            &span,
        )?;
        // saturate: two parts of the return at most
        let count = u32::try_from(findings.len()).unwrap_or(u32::MAX);
        let text = match findings.as_slice() {
            [] => String::new(),
            [one] => one.message.clone(),
            _ => format!(
                "Не збігаються з обліком податкові зобов'язання і податковий кредит за {}",
                span.label
            ),
        };
        let severity = if count == 0 {
            Severity::Info
        } else {
            Severity::Warning
        };
        let target = Target::Report {
            code: DECLARATION_LINES.to_string(),
            params: Some(
                [
                    ("from".to_string(), serde_json::json!(span.from)),
                    ("to".to_string(), serde_json::json!(span.to)),
                ]
                .into_iter()
                .collect(),
            ),
            run: true,
        };
        Ok(SignalValue::new(count, text, severity, target))
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.deadline_signal(unregistered());
    m.signals(RegistrationSuspended);
    m.signals(UnconfirmedIncoming);
    m.signals(IncomingAwaiting);
    m.signals(NotDrawnUp);
    m.signals(PurchasesWithoutInvoice);
    m.signals(DeclarationMismatch);
}
