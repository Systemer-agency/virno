//! Report `payroll.diia_city_qualified_income` «Дія Сіті: частка кваліфікованого доходу»: a
//! period's net revenue and royalties by kind of activity of ч. 4 ст. 5 Закону № 1667-IX, the
//! qualified and total income, and their share against 90 % (п. 4 ч. 1 ст. 5;
//! [`crate::payroll::queries::diia::qualified`]).

use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::{FieldSet, Ref, ReportParams};
use engine::typed::{ReportRow, ReportRowValues, TypedRow};

use crate::payroll::reports::common::read_params_dates;

use crate::payroll::queries::diia::qualified::qualified_share;
use crate::payroll::reports::diia_city_annual::{share_notice, unmarked_notice};
use crate::payroll::rules::notices::PayrollReportNotice;

/// Code of the report.
pub const QUALIFIED_REPORT: &str = "payroll.diia_city_qualified_income";

/// The columns of the report (`QualifiedRow::columns()`); the row builders write the cells with the
/// keys `C.<column>`.
#[derive(ReportRow, Debug, Clone, Default, PartialEq)]
pub struct QualifiedRow {
    #[column(label = "Вид діяльності (ч. 4 ст. 5)")]
    pub label: Option<String>,
    #[column(label = "Чистий дохід від реалізації, грн")]
    pub revenue: Option<Amount>,
    #[column(label = "Роялті, грн")]
    pub royalty: Option<Amount>,
    #[column(label = "Разом, грн")]
    pub total: Option<Amount>,
    #[column(label = "Кваліфікований дохід, грн")]
    pub qualified: Option<Amount>,
}

/// The identifiers of the columns.
const C: QualifiedRowFields = QualifiedRow::F;

/// The report «Дія Сіті: частка кваліфікованого доходу».
pub struct QualifiedReport;

/// The parameters of the report: the organization and the period.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct QualifiedParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "З")]
    pub from: chrono::NaiveDate,
    #[field(label = "По")]
    pub to: chrono::NaiveDate,
}

impl Report for QualifiedReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(QUALIFIED_REPORT, "Дія Сіті: частка кваліфікованого доходу")
            .params(QualifiedParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let f = QualifiedParams::F;
        let p: QualifiedParams = read_params_dates(params, &[f.from.name(), f.to.name()])?;
        let (org, from, to) = (p.org.id(), p.from, p.to);
        if to < from {
            return Err(Error::field("to", "Кінець періоду раніше за початок"));
        }
        let s = qualified_share(ctx, &org, from, to)?;
        let mut result = ReportResult::new(
            "Дія Сіті: частка кваліфікованого доходу",
            format!(
                "{} – {} (п. 4 ч. 1 ст. 5, ст. 1 ч. 1 п. 3, 5 Закону № 1667-IX)",
                kernel::format_date_ua(from),
                kernel::format_date_ua(to)
            ),
            QualifiedRow::columns(),
        );
        for l in &s.lines {
            result.rows.push(
                ReportRow::new(0)
                    .cell(C.label.name(), l.label())
                    .amount(C.revenue.name(), l.revenue)
                    .amount(C.royalty.name(), l.royalty)
                    .amount(C.total.name(), l.total())
                    .amount(
                        C.qualified.name(),
                        if l.qualified() {
                            l.total()
                        } else {
                            Amount::ZERO
                        },
                    ),
            );
        }
        let revenue: Amount = s.lines.iter().map(|l| l.revenue).sum();
        let royalty: Amount = s.lines.iter().map(|l| l.royalty).sum();
        result.totals.write(C.revenue, revenue);
        result.totals.write(C.royalty, royalty);
        result.totals.write(C.total, s.total);
        result.totals.write(C.qualified, s.qualified);
        if let Some(share) = s.share {
            result
                .totals
                .put("share", share.value().normalize().to_string());
        }
        result.notice(share_notice(&s));
        result.notices(unmarked_notice(&s));
        result.notice(engine::notice::Notice::new(PayrollReportNotice::ReportMethodNote, "Загальний дохід — чистий дохід від реалізації (обороти 70 без ПДВ і закриття на 79, як рядок 2000 ф. 2) і роялті на 719 за статтями доходів з ознакою «Дія Сіті: роялті від виду діяльності»; інші операційні, фінансові доходи й курсові різниці не враховуються. Висновок аудитора щодо частки програма не формує"));
        Ok(result)
    }
}

/// The places of the report in the menu, in order: registered with it as `Menu::place`
/// (the metadata do not place the type).
pub(crate) fn placements() -> [Placement; 2] {
    [
        Placement::new("payroll", "reports", 97)
            .visible(Visibility::flag(engine::ProfileFlag::DiiaCityResident)),
        Placement::new("reporting", "regulatory", 26)
            .label("Дія Сіті: частка кваліфікованого доходу")
            .visible(Visibility::flag(engine::ProfileFlag::DiiaCityResident)),
    ]
}
