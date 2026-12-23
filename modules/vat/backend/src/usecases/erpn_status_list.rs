//! `vat.erpnStatus.list {org, period}`: the ЄРПН state of a month's tax invoices and adjustments.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;
use engine::usecase::OutputSchema;

use crate::invoices::registers::erpn::simulator::{StatusLine, issued_documents, status_line};

engine::input! {
    #[derive(Debug)]
    pub struct ErpnStatusInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
    }
}

pub struct ErpnStatusList;

impl Query for ErpnStatusList {
    const NAME: &'static str = "vat.erpnStatus.list";
    /// A method of the processor «Реєстр ПН і ЄРПН»: `VIEW`.
    const ACCESS: Access = Access::processor("vat.registry", ProcAction::View);
    const DESCRIPTION: &'static str = "Стани ПН / РК у ЄРПН за період";
    const STABILITY: engine::usecase::Stability = engine::usecase::Stability::Beta;
    /// No such organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = ErpnStatusInput;
    type Output = Vec<StatusLine>;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn output() -> Option<OutputSchema> {
        Some(OutputSchema::table(
            "",
            "Податкові накладні й розрахунки коригування",
            status_line_columns(),
        ))
    }

    fn execute(
        &self,
        input: ErpnStatusInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<Vec<StatusLine>> {
        super::require_org(ctx, &input.org)?;
        let today = ctx.today();
        issued_documents(
            ctx,
            &input.org,
            input.period.first_day(),
            input.period.last_day(),
        )?
        .iter()
        .map(|d| status_line(ctx, d, today))
        .collect()
    }
}

/// The columns of a [`StatusLine`] (`vat.erpnStatus.list`, `vat.deadline.list`).
pub(crate) fn status_line_columns() -> Vec<FieldMeta> {
    use crate::invoices::registers::erpn::ErpnStatus as S;
    let statuses = [
        S::NotSubmitted,
        S::Registered,
        S::Suspended,
        S::Rejected,
        S::AwaitingBuyer,
    ];
    let values: Vec<(&str, &str)> = statuses.iter().map(|s| (s.code(), s.label())).collect();
    vec![
        FieldMeta::document_ref("docId", "Документ", "document"),
        FieldMeta::string("type", "Вид документа (код)"),
        FieldMeta::string("typeLabel", "Вид документа"),
        FieldMeta::string("kind", "Вид коригування")
            .hint("decrease — зменшення, increase — збільшення"),
        FieldMeta::string("number", "Номер"),
        FieldMeta::date("date", "Дата"),
        FieldMeta::boolean("posted", "Проведено"),
        FieldMeta::reference("counterparty", "Контрагент", "counterparty"),
        FieldMeta::amount("total", "Сума з ПДВ"),
        FieldMeta::amount("vat", "ПДВ"),
        FieldMeta::enumeration("status", "Стан у ЄРПН", &values).outcomes(&[
            ("NOT_SUBMITTED", ValueOutcome::Pending),
            ("REGISTERED", ValueOutcome::Done),
            ("SUSPENDED", ValueOutcome::Attention),
            ("REJECTED", ValueOutcome::Failed),
            ("AWAITING_BUYER", ValueOutcome::Pending),
        ]),
        FieldMeta::string("statusLabel", "Стан (текст)"),
        FieldMeta::text("reason", "Причина"),
        FieldMeta::date("deadline", "Граничний строк реєстрації"),
        FieldMeta::int("daysLeft", "Залишилось днів")
            .hint("Від'ємне — прострочено; порожньо — зареєстровано"),
        FieldMeta::int("daysLate", "Днів прострочення"),
        FieldMeta::amount("penalty", "Штраф")
            // The rate under martial law is of п. 90, not of ст. 120-1; the column has one hint for
            // all the lines, so it names both scales.
            .hint("Нарахований або прогноз на сьогодні: для ПН і РК, складених з 16.01.2023, — п. 90 підрозд. 2 розд. XX ПКУ, складених раніше — п. 120-1.1 ПКУ (за складеними з 01.02.2022 по 31.05.2022 штраф не розраховується)"),
        FieldMeta::string("regNumber", "Реєстраційний номер"),
        FieldMeta::date("registeredAt", "Дата реєстрації"),
    ]
}
