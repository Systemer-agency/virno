//! Report `hr.pfu_payment_notice` «Дані для повідомлення про виплату страхових коштів (ПФУ)»: the
//! rows of the повідомлення про виплату страхових коштів застрахованим особам (Порядок фінансування
//! страхувальників, постанова правління ПФУ від 19.08.2025 № 28-1, додаток 2). They cover the sick
//! leaves and maternity leaves whose funds the Fund credited in the period, with the deadline of 30
//! calendar days after the funds (п. 11). Графи 8 and 9 are the date and the sum of the payment to
//! the insured: the benefit at the expense of the Fund before taxes, dated by the last salary
//! payment of the month that accrued the leave (account 663). The rows come from
//! [`crate::hr::queries::pfu_claims`].

use chrono::NaiveDate;
use engine::prelude::*;
use engine::report::CellStyle;
use engine::typed::{FieldSet, ReportParams, ReportRowValues};

use crate::domain::text::fmt_date;
use crate::hr::queries::pfu_claims::{self, ClaimRow};
use crate::hr::reports::common::{OrgParams, check_range, read_params};
use crate::hr::rules::notices::HrReportNotice;
use engine::notice::Notice;

/// `hr.pfu_payment_notice`.
pub struct PfuPaymentNotice;

const TITLE: &str = "Дані для повідомлення про виплату страхових коштів (ПФУ)";

/// The parameters: the period the funds of the Fund were credited.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct PfuPaymentNoticeParams {
    #[field(flatten)]
    pub org: OrgParams,
    #[field(label = "Кошти зараховано з")]
    pub from: NaiveDate,
    #[field(label = "Кошти зараховано по")]
    pub to: NaiveDate,
}

/// A row of the повідомлення (додаток 2): a certificate whose funds were credited.
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq)]
pub struct PaymentNoticeRow {
    #[column(label = "№ з/п")]
    pub n: i64,
    #[column(label = "Прізвище")]
    pub last_name: String,
    #[column(label = "Власне ім'я")]
    pub first_name: String,
    #[column(label = "По батькові")]
    pub middle_name: String,
    #[column(label = "РНОКПП")]
    pub rnokpp: String,
    #[column(label = "Номер листка")]
    pub certificate: String,
    #[column(label = "Дата виплати")]
    pub paid_on: Option<NaiveDate>,
    /// A zero is blank.
    #[column(label = "Сума виплати")]
    pub paid_amount: Option<Amount>,
    #[column(label = "Кошти ПФУ зараховано")]
    pub funds: Option<NaiveDate>,
    #[column(label = "Строк повідомлення")]
    pub notice_deadline: Option<NaiveDate>,
    #[column(label = "Повідомлення")]
    pub notice_status: String,
    #[column(label = "Документ")]
    pub document: String,
}

/// The totals: the sum paid (zero included).
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq)]
struct PaymentNoticeTotals {
    #[column(label = "Сума виплати")]
    paid_amount: Amount,
}

fn row(n: usize, r: &ClaimRow) -> ReportRow {
    let cells = PaymentNoticeRow {
        n: kernel::count::len_i64(n),
        last_name: r.person.last_name.clone(),
        first_name: r.person.first_name.clone(),
        middle_name: r.person.middle_name.clone(),
        rnokpp: r.person.rnokpp.clone(),
        certificate: r.certificate.clone(),
        paid_on: r.paid_on,
        paid_amount: (!r.paid_amount.is_zero()).then_some(r.paid_amount),
        funds: r.funds,
        notice_deadline: r.notice.deadline(),
        notice_status: r.notice.text(""),
        document: format!("{} від {}", r.doc_number, fmt_date(r.doc_date)),
    };
    let mut row =
        ReportRow::of(0, &cells).drill(PaymentNoticeRow::F.document, Drill::document(r.doc));
    if r.notice.missed() {
        row.cell_formats.insert(
            PaymentNoticeRow::F.notice_status.name().into(),
            CellStyle::Negative,
        );
    }
    row
}

impl Report for PfuPaymentNotice {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("hr.pfu_payment_notice", TITLE)
            .params(PfuPaymentNoticeParams::field_metas())
            .sortable(false)
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: PfuPaymentNoticeParams = read_params(params)?;
        let org = p.org.id();
        let (from, to) = check_range(p.from, p.to, PfuPaymentNoticeParams::F.to.name())?;
        let mut result = ReportResult::new(
            TITLE,
            format!(
                "Кошти ПФУ зараховано {}–{}. Порядок фінансування страхувальників (постанова правління ПФУ від 19.08.2025 № 28-1), додаток 2: повідомлення — не пізніше {} календарних днів з дати зарахування коштів на окремий рахунок (п. 11). Сума виплати — допомога коштом ПФУ до утримання податків; дата — остання виплата зарплати за місяць нарахування (рахунок 663)",
                fmt_date(from),
                fmt_date(to),
                crate::hr::reports::hr_pfu_claim::days_text(
                    crate::hr::model::norms::keys::PFU_NOTICE_DAYS
                        .on(ctx, to)?
                        .map(|d| d.get().unsigned_abs())
                )
            ),
            PaymentNoticeRow::columns(),
        );
        let mut total = Amount::ZERO;
        let mut overdue = 0;
        let mut unpaid = 0;
        let rows = pfu_claims::load(ctx, &org)?
            .into_iter()
            .filter(|r| r.funds.is_some_and(|d| from <= d && d <= to));
        for (i, r) in rows.enumerate() {
            total += r.paid_amount;
            if matches!(r.notice, pfu_claims::Term::Overdue(_)) {
                overdue += 1;
            }
            if r.paid_on.is_none() {
                unpaid += 1;
            }
            result.rows.push(row(i + 1, &r));
        }
        result.totals = PaymentNoticeTotals { paid_amount: total }.cells();
        if overdue > 0 {
            result.notice(Notice::new(
                HrReportNotice::PfuPaymentNoticeOverdue,
                format!(
                    "Строк подання повідомлення про виплату минув: листків — {overdue} (п. 11 Порядку № 28-1; неподання протягом 3 місяців — підстава для позапланової перевірки, п. 13)"
                ),
            ));
        }
        if unpaid > 0 {
            result.notice(Notice::new(
                HrReportNotice::PfuPaymentNoticeUnpaid,
                format!(
                    "Без проведеної виплати зарплати за місяць нарахування: листків — {unpaid}; повідомлення подається після виплати"
                ),
            ));
        }
        Ok(result)
    }
}
