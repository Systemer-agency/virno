//! `statements.category.set {org, year, category?, reason?, assets?, revenue?, employees?}` —
//! records the category of the enterprise for `year` in the register `org_category`: the
//! computed one or, with `category`, a manual one with the reason (a «повніша»
//! reporting framework is chosen in the organization card, ст. 11 Закону № 996-XIV).

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;

use crate::domain::category::Category;
use crate::queries::category::{Entered, compute_for_year};
use crate::queries::store::{self, CategoryRecord};

engine::input! {
    #[derive(Debug)]
    pub struct SetCategoryInput {
        org: ["required", "uuid"],
        year: ["required", "integer"],
        category: [{"one_of": Category}],
        reason: ["trim", "string"],
        assets: ["amount"],
        revenue: ["amount"],
        employees: [{"min_number": 0}, "integer"],
    }
}

pub struct CategorySet;

engine::receipt! {
    /// What `statements.category.set` wrote: the category of `org` for `year`.
    pub struct CategoryWritten {
        pub org: Id,
        pub year: i64,
    }
}

impl Command for CategorySet {
    const NAME: &'static str = "statements.category.set";
    /// A method of the screen «Фінансова звітність: комплект і затвердження» that writes, so it
    /// needs `RUN` on the processor.
    const ACCESS: Access = Access::processor("statements.packageScreen", ProcAction::Run);
    const DESCRIPTION: &'static str =
        "Записати категорію підприємства на рік (розраховану або вручну з причиною)";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("year", "Рік"),
        ("category", "Категорія"),
        ("reason", "Причина"),
        ("assets", "Балансова вартість активів"),
        ("revenue", "Чистий дохід"),
        ("employees", "Середня кількість працівників"),
    ];
    /// The journal group: a setting of the statements.
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Reporting);
    /// It writes the record of the register `org_category`.
    const EFFECT: WriteEffect = WriteEffect::Reporting;
    type Input = SetCategoryInput;
    /// The organization and the year written; the answer is the record read again.
    type Output = CategoryWritten;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<CategoryRecord>()
    }

    fn respond(&self, done: &CategoryWritten, ctx: &dyn InteractiveReads) -> Result<Value> {
        let year = i32::try_from(done.year)
            .map_err(|_| Error::internal(format!("рік категорії {}", done.year)))?;
        let record = store::category_record(ctx, &done.org, year)?.ok_or_else(|| {
            Error::internal(format!("немає категорії підприємства за {year} рік"))
        })?;
        Ok(serde_json::to_value(record)?)
    }

    fn execute(&self, input: SetCategoryInput, ctx: &mut WriteCtx<'_>) -> Result<CategoryWritten> {
        super::require_legal_org(ctx, &input.org)?;
        let year = super::check_year(input.year)?;
        let c = compute_for_year(
            &ctx.read(),
            &input.org,
            year,
            Entered {
                assets: input
                    .assets
                    .map(|a| crate::domain::category::Hryvnias::new(a.decimal())),
                revenue: input
                    .revenue
                    .map(|a| crate::domain::category::Hryvnias::new(a.decimal())),
                employees: input.employees,
            },
        )?;
        let manual = input.category.map(|c| c.get());
        // saturate: a missing reason becomes an empty one
        let reason = input.reason.clone().unwrap_or_default();
        if manual.is_some_and(|m| m != c.category) && reason.trim().is_empty() {
            return Err(Error::field(
                "reason",
                "Вкажіть причину: категорія відрізняється від розрахованої за показниками",
            ));
        }
        let record = CategoryRecord {
            year,
            // saturate: without a manually chosen category, the computed one is used
            category: manual.unwrap_or(c.category),
            computed: Some(c.category),
            assets: Some(Amount::new(c.indicators.assets.decimal())),
            revenue: Some(Amount::new(c.indicators.revenue.decimal())),
            employees: Some(c.indicators.employees),
            rate: Some(c.indicators.rate),
            source: if manual.is_some_and(|m| m != c.category) {
                store::CategorySource::Manual
            } else {
                store::CategorySource::Auto
            },
            reason,
        };
        store::set_category_record(ctx, &input.org, &record)?;
        Ok(CategoryWritten {
            org: *input.org,
            year: i64::from(year),
        })
    }
}
