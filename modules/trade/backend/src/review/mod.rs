//! The signals «Потребує уваги» of «Продаж» and «Закупівля»: what waits for the work of the area,
//! with no separate rule over the books. Each counts the lines of its report by the same function
//! the report reads, with the same filter, so the number of the tile is what the report it opens
//! shows:
//!
//! * **«Рахунки покупцям без оплати»** — [`crate::queries::unpaid_invoices`], the report
//!   `trade.unpaid_invoices`;
//! * **«Прострочена заборгованість покупців»** and **«Прострочена заборгованість постачальникам»**
//!   — the debts overdue beyond the first interval of `trade.aging_intervals_days`
//!   ([`crate::queries::settlement_debts`]), the report «Стан розрахунків з контрагентами» with the
//!   filter «Лише договори з простроченням понад перший інтервал»;
//! * **«Граничні строки розрахунків за експортом»** and **«… за імпортом»** — the operations under
//!   the currency supervision of their limit term ([`crate::queries::fx_supervision`]), the report
//!   «Контроль граничних строків розрахунків ЗЕД» by the kind of the operation. An export of
//!   services is under no limit term (Постанова НБУ № 67 п. 1 пп. 5) and is not counted.

use engine::Severity;
use engine::access::Perm;
use engine::platform::api::target::Target;
use engine::prelude::*;
use engine::review::{ReviewCtx, SignalMeta, SignalScope, SignalSource, SignalValue};
use engine::sections::Section;
use kernel::words::counted;
use serde_json::json;

use crate::documents::common::Side;
use crate::model::settings::AGING_INTERVALS_DAYS;
use crate::queries::fx_supervision::{FxKind, open_operations};
use crate::queries::settlement_debts::{contract_debts, overdue_days, overdue_over};
use crate::queries::unpaid_invoices::unpaid_invoices;
use crate::reports::settlements::OVERDUE_BEYOND_FIRST;
use crate::reports::{FX_SETTLEMENT_TERMS, SETTLEMENTS, UNPAID_INVOICES};

/// The code of «Рахунки покупцям без оплати».
pub const UNPAID_INVOICES_SIGNAL: &str = "trade.unpaid_invoices";
/// The code of «Прострочена заборгованість покупців».
pub const CUSTOMER_DEBTS: &str = "trade.overdue_receivables";
/// The code of «Прострочена заборгованість постачальникам».
pub const SUPPLIER_DEBTS: &str = "trade.overdue_payables";
/// The code of «Граничні строки розрахунків за експортом».
pub const FX_EXPORT: &str = "trade.fx_export_terms";
/// The code of «Граничні строки розрахунків за імпортом».
pub const FX_IMPORT: &str = "trade.fx_import_terms";

const UNPAID_SUBJECTS: &[Perm] = &[Perm::report(UNPAID_INVOICES)];
const SETTLEMENTS_SUBJECTS: &[Perm] = &[Perm::report(SETTLEMENTS)];
const FX_SUBJECTS: &[Perm] = &[Perm::report(FX_SETTLEMENT_TERMS)];

/// The forms of «день» after a number.
const DAYS: [&str; 3] = ["день", "дні", "днів"];

/// A report for today, generated immediately.
fn report(code: &str, params: &[(&str, Value)]) -> Target {
    Target::Report {
        code: code.to_string(),
        params: Some(
            params
                .iter()
                .map(|(k, v)| ((*k).to_string(), v.clone()))
                .collect(),
        ),
        run: true,
    }
}

/// «Рахунки покупцям без оплати».
struct UnpaidInvoices;

impl SignalSource for UnpaidInvoices {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            UNPAID_INVOICES_SIGNAL,
            crate::reports::unpaid_invoices::TITLE,
            "Рахунки покупцям, строк оплати яких минув, із залишком, який не оплачено документами \
             оплати з посиланням на рахунок і не відвантажено реалізаціями на його підставі. Строк — \
             «Оплатити до», без неї — дата рахунку плюс налаштування; рахунки, прострочені довше за останній інтервал прострочення, не враховано. Оплата за договором без \
             посилання на рахунок рахунку не гасить. Рахунок не первинний документ: облік \
             розрахунків веде договір",
            UNPAID_SUBJECTS,
        )
        .task("Нагадати покупцям про неоплачені рахунки")
        .place(Section::Sales, 20)
        .today()
        .heavy()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let lines = unpaid_invoices(&read, &scope.org, scope.today)?;
        let target = report(UNPAID_INVOICES, &[("date", json!(scope.today))]);
        let count = u32::try_from(lines.len()).map_err(Error::internal)?;
        if count == 0 {
            return Ok(SignalValue::new(0, "", Severity::Warning, target));
        }
        let uah: Vec<_> = lines
            .iter()
            .filter(|u| !engine::fx::is_foreign(&u.currency))
            .collect();
        let amount: Amount = uah.iter().map(|u| u.rest).sum();
        let oldest = lines.iter().map(|u| u.due).min();
        let mut text = match oldest {
            Some(d) => format!(
                "Рахунків — {count}, найдавніший строк оплати — {}",
                kernel::format_date_ua(d)
            ),
            None => format!("Рахунків — {count}"),
        };
        // The invoices in a currency: counted, their rests not added to the hryvnias.
        let mut foreign: std::collections::BTreeMap<&str, (u32, Amount)> = Default::default();
        for u in lines.iter().filter(|u| engine::fx::is_foreign(&u.currency)) {
            let e = foreign
                .entry(u.currency.as_str())
                .or_insert((0, Amount::ZERO));
            e.0 += 1;
            e.1 += u.rest;
        }
        for (cur, (n, rest)) in &foreign {
            text.push_str(&format!(
                "; у валюті {cur} — {n} на {}",
                engine::format::amount(*rest)
            ));
        }
        let hinted = lines
            .iter()
            .filter(|u| u.unreferenced_advance.is_positive())
            .count();
        if hinted > 0 {
            text.push_str(&format!(
                "; у {hinted} з них за договором є аванс покупця без посилання на рахунок — \
                 вкажіть рахунок у документі оплати"
            ));
        }
        let mut v = SignalValue::new(count, text, Severity::Warning, target);
        if !uah.is_empty() {
            v = v.amount(amount);
        }
        if let Some(d) = oldest {
            v = v.date(d);
        }
        Ok(v)
    }
}

/// «Прострочена заборгованість покупців» and «… постачальникам»: the debts overdue beyond the first
/// aging interval.
struct OverdueDebts {
    side: Side,
}

impl OverdueDebts {
    fn code(&self) -> &'static str {
        match self.side {
            Side::Customer => CUSTOMER_DEBTS,
            Side::Supplier => SUPPLIER_DEBTS,
        }
    }
}

impl SignalSource for OverdueDebts {
    fn meta(&self) -> SignalMeta {
        let (label, task, explain, section, order) = match self.side {
            Side::Customer => (
                "Прострочена заборгованість покупців",
                "Нагадати покупцям про борг",
                "Покупці, у яких частина заборгованості прострочена понад перший інтервал звіту \
                 «Стан розрахунків з контрагентами»; сума — ця частина. Строк — «Оплатити до» \
                 документа, інакше строк оплати договору, інакше дата відвантаження (ЦК ст. 692 \
                 ч. 1); оплата без документа-підстави гасить найдавніший борг договору. Для послуг \
                 без строку в договорі прострочення рахується від дати акта",
                Section::Sales,
                30,
            ),
            Side::Supplier => (
                "Прострочена заборгованість постачальникам",
                "Сплатити борг постачальникам",
                "Постачальники, заборгованість перед якими частково прострочена понад перший \
                 інтервал звіту «Стан розрахунків з контрагентами»; сума — ця частина. Строк — \
                 «Оплатити до» документа, інакше строк оплати договору, інакше дата надходження \
                 (ЦК ст. 692 ч. 1); оплата без документа-підстави гасить найдавніший борг \
                 договору. Для послуг без строку в договорі прострочення рахується від дати акта",
                Section::Purchases,
                20,
            ),
        };
        SignalMeta::new(self.code(), label, explain, SETTLEMENTS_SUBJECTS)
            .task(task)
            .place(section, order)
            .today()
            .heavy()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let on = scope.today;
        let intervals = AGING_INTERVALS_DAYS.get(&read)?;
        // saturate: the setting always has at least one interval (its bounds)
        let first = intervals.first().map_or(0, |d| d.get());
        let target = report(
            SETTLEMENTS,
            &[
                ("date", json!(on)),
                ("side", json!(self.side.code())),
                (OVERDUE_BEYOND_FIRST, json!(true)),
            ],
        );
        let mut parties = std::collections::BTreeSet::new();
        let mut amount = Amount::ZERO;
        let mut oldest: Option<Date> = None;
        for d in contract_debts(&read, &scope.org, on, Some(self.side), None)? {
            for p in overdue_over(&d, on, first) {
                parties.insert(d.counterparty);
                amount += p.amount;
                oldest = Some(oldest.into_iter().fold(p.due, Date::min));
            }
        }
        let count = u32::try_from(parties.len()).map_err(Error::internal)?;
        let Some(due) = oldest else {
            return Ok(SignalValue::new(0, "", Severity::Warning, target));
        };
        let who = match self.side {
            Side::Customer => "Покупців",
            Side::Supplier => "Постачальників",
        };
        let text = format!(
            "{who} — {count}, прострочено понад {}; найбільше — {}",
            counted(first, DAYS),
            counted(overdue_days(on, due), DAYS)
        );
        Ok(SignalValue::new(count, text, Severity::Warning, target)
            .amount(amount)
            .date(due))
    }
}

/// «Граничні строки розрахунків за експортом» and «… за імпортом».
struct FxTerms {
    kind: FxKind,
}

impl SignalSource for FxTerms {
    fn meta(&self) -> SignalMeta {
        let (code, label, task, explain, section, order) = match self.kind {
            FxKind::Export => (
                FX_EXPORT,
                "Граничні строки розрахунків за експортом",
                "Отримати виручку за експорт",
                "Експорт товарів, виручку за яким ще не отримано, — під граничним строком розрахунків \
                 з дня митного оформлення (Закон № 2473-VIII ст. 13; Постанова НБУ № 18 п. 14-2); \
                 прострочені — окремим числом. Експорт послуг і робіт, крім транспортних, \
                 граничного строку не має (Постанова НБУ № 67 п. 1 пп. 5) і не враховується; \
                 транспортні послуги програма не відстежує",
                Section::Sales,
                50,
            ),
            FxKind::ImportAdvance => (
                FX_IMPORT,
                "Граничні строки розрахунків за імпортом",
                "Отримати поставку за імпортом",
                "Аванси за імпорт товарів чи послуг за договорами з позначкою «Імпорт: аванс під \
                 граничним строком», за якими ще немає поставки, — під граничним строком \
                 розрахунків з дня оплати (Закон № 2473-VIII ст. 13; Постанова НБУ № 18 п. 14-2); \
                 прострочені — окремим числом",
                Section::Purchases,
                40,
            ),
        };
        SignalMeta::new(code, label, explain, FX_SUBJECTS)
            .task(task)
            .place(section, order)
            .today()
            .heavy()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let on = scope.today;
        let target = report(
            FX_SETTLEMENT_TERMS,
            &[("date", json!(on)), ("kind", json!(self.kind.code()))],
        );
        let mut overdue = Vec::new();
        let mut ahead = Vec::new();
        for op in open_operations(&read, scope.org, MomentBound::end_of_day(on), None)? {
            if op.kind != self.kind {
                continue;
            }
            if op.deadline < on {
                overdue.push(op.deadline);
            } else {
                ahead.push(op.deadline);
            }
        }
        overdue.sort();
        ahead.sort();
        let count = u32::try_from(overdue.len() + ahead.len()).map_err(Error::internal)?;
        let n_overdue = u32::try_from(overdue.len()).map_err(Error::internal)?;
        let horizon = kernel::dates::add_days(on, scope.horizon_days);
        let (text, severity, date) = match (overdue.first(), ahead.first()) {
            (None, None) => (String::new(), Severity::Info, None),
            (Some(d), _) => (
                format!(
                    "Прострочено — {n_overdue}, найдавніший граничний строк — {}",
                    kernel::format_date_ua(*d)
                ),
                Severity::Error,
                Some(*d),
            ),
            (None, Some(d)) => (
                format!(
                    "Найближчий граничний строк — {}",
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
            v = v.overdue(n_overdue);
        }
        if let Some(d) = date {
            v = v.date(d);
        }
        Ok(v)
    }
}

/// Registers the signals.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.signals(UnpaidInvoices);
    m.signals(OverdueDebts {
        side: Side::Customer,
    });
    m.signals(OverdueDebts {
        side: Side::Supplier,
    });
    m.signals(FxTerms {
        kind: FxKind::Export,
    });
    m.signals(FxTerms {
        kind: FxKind::ImportAdvance,
    });
}
