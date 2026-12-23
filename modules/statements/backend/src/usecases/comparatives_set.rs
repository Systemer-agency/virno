//! `statements.comparatives.set {org, form, year, month?, column, edition?, lines:[{line, exact?,
//! presented?, comment?}]}`: comparative figures of a form entered manually. `begin` is the balance
//! sheet on 31.12 of the previous year, `previous` the same period of the previous year (`month` is
//! the end of the period: 3, 6, 9 or 12). They take priority over the ledger; an empty `lines`
//! removes them.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;

use crate::model::edition::{self, FormKind};
use crate::queries::store::{self, Comparative, ComparativeColumn};

engine::input! {
    #[derive(Debug)]
    pub struct SetComparativesInput {
        org: ["required", "uuid"],
        form: ["required", "string"],
        year: ["required", "integer"],
        // not-a-norm: technical: a calendar constant, the last months of the quarters 3, 6, 9, 12
        month: [{"default": 12}, {"one_of": [3, 6, 9, 12]}],
        column: ["required", {"one_of": ComparativeColumn}],
        edition: ["string"],
        lines: ["required", {"list_of_objects": {
            line: ["trim", "required", "string"],
            exact: ["amount"],
            presented: ["number"],
            comment: ["trim", "string"],
        }}],
    }
}

pub struct ComparativesSet;

impl Command for ComparativesSet {
    const NAME: &'static str = "statements.comparatives.set";
    /// A method of the screen «Фінансова звітність: комплект і затвердження» that writes, so it
    /// needs `RUN` on the processor.
    const ACCESS: Access = Access::processor("statements.packageScreen", ProcAction::Run);
    const DESCRIPTION: &'static str =
        "Ввести порівняльні показники форми (на початок року або за попередній рік)";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("form", "Форма звітності"),
        ("year", "Рік"),
        ("month", "Місяць кінця періоду"),
        ("column", "Графа"),
        ("edition", "Видання форми"),
        ("lines", "Рядки"),
        ("lines.line", "Код рядка"),
        ("lines.exact", "Точне значення, грн"),
        ("lines.presented", "Подане значення, тис. грн"),
        ("lines.comment", "Коментар"),
    ];
    /// The journal group: a setting of the statements.
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Reporting);
    /// It replaces the comparatives of a column of the form.
    const EFFECT: WriteEffect = WriteEffect::Reporting;
    type Input = SetComparativesInput;
    /// The form and year written; the response is what the database holds for the form in that year
    /// after the save.
    type Output = super::FormYear;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Vec<Comparative>>()
    }

    fn respond(&self, done: &super::FormYear, ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(store::comparatives(
            ctx,
            &done.org,
            Some(done.form()?),
            done.year()?,
        )?)?)
    }

    fn execute(
        &self,
        input: SetComparativesInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<super::FormYear> {
        super::require_legal_org(ctx, &input.org)?;
        let year = super::check_year(input.year)?;
        let form = edition::form_code(&input.form).ok_or_else(|| {
            Error::field(
                "form",
                format!("Невідома форма фінансової звітності «{}»", input.form),
            )
        })?;
        let month: u32 = match input.month {
            // not-a-norm: technical: a calendar constant, the last months of the quarters 3, 6, 9,
            // 12
            3 => 3,
            6 => 6,
            9 => 9,
            _ => 12,
        };
        let to = chrono::NaiveDate::from_ymd_opt(year, month, 1)
            .and_then(|d| d.checked_add_months(chrono::Months::new(1)))
            .and_then(|d| d.pred_opt())
            .ok_or_else(|| Error::field("year", "Некоректний період"))?;
        let ed = edition::select(form, to, input.edition.as_deref())
            .map_err(|e| Error::field("edition", e))?;
        let column = input.column.get();
        let wrong_column = match ed.kind {
            FormKind::Balance => column != ComparativeColumn::Begin,
            FormKind::Income
            | FormKind::CashFlow
            | FormKind::CashFlowIndirect
            | FormKind::Equity
            | FormKind::Notes => column != ComparativeColumn::Previous,
        };
        if wrong_column {
            return Err(Error::field(
                "column",
                if ed.kind == FormKind::Balance {
                    "Для балансу порівняльна графа — «на початок звітного року» (begin)"
                } else {
                    "Для цієї форми порівняльна графа — «за аналогічний період попереднього року» (previous)"
                },
            ));
        }
        let mut errors = Vec::new();
        let mut lines = Vec::new();
        for (i, l) in input.lines.iter().enumerate() {
            if ed.line(&l.line).is_none_or(|d| !d.has_value()) {
                errors.push(FieldError::new(
                    format!("lines[{i}].line"),
                    format!(
                        "Рядки, рядок {}: рядка {} немає у {}",
                        i + 1,
                        l.line,
                        ed.display()
                    ),
                ));
                continue;
            }
            if l.exact.is_none() && l.presented.is_none() {
                errors.push(FieldError::new(
                    format!("lines[{i}].exact"),
                    format!(
                        "Рядки, рядок {}: вкажіть точне (грн) або подане (тис. грн) значення",
                        i + 1
                    ),
                ));
                continue;
            }
            lines.push(Comparative {
                form: form.to_string(),
                edition: ed.edition.clone(),
                year,
                month: if column == ComparativeColumn::Begin {
                    0
                } else {
                    month
                },
                column: column.code().to_string(),
                line: l.line.clone(),
                exact: l.exact.map(|a| *a),
                presented: l
                    .presented
                    .map(|d| crate::queries::run::Thousands::as_filed(*d)),
                source: store::ComparativeSource::Manual,
                // saturate: a missing comment becomes an empty one
                comment: l.comment.clone().unwrap_or_default(),
            });
        }
        Error::check(errors)?;
        let m = if column == ComparativeColumn::Begin {
            0
        } else {
            month
        };
        store::set_comparatives(
            ctx,
            &input.org,
            (form, &ed.edition, year, m, column.code()),
            &lines,
        )?;
        super::FormYear::of(*input.org, form, year, 0)
    }
}
