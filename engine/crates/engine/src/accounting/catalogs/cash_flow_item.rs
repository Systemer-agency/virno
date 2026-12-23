//! `cash_flow_item`: the items of the cash flow statement with their lines of form № 3 and the
//! built-in list.

use serde_json::{Value, json};

use super::checks::data_error;
use crate::catalog::CatalogType;
use crate::error::{FieldError, Result};
use crate::fields::Row;
use crate::kinds::CashFlowItem;
use crate::meta::{CatalogTypeMeta, FieldSemantic};
use crate::posting::PostingReads;
use crate::typed::{CardDraft, CatalogFields, CatalogInvariants, FieldEnum, FieldSet, Kind};

/// The direction of a cash flow item (`cash_flow_item.direction`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CashFlowDirection {
    #[value(code = "IN", label = "Надходження")]
    In,
    #[value(code = "OUT", label = "Вибуття")]
    Out,
    #[value(code = "BOTH", label = "Обидва")]
    Both,
}

impl CashFlowDirection {
    /// Whether the item has receipts (a line «надходження» of form № 3).
    pub fn has_in(self) -> bool {
        match self {
            CashFlowDirection::In | CashFlowDirection::Both => true,
            CashFlowDirection::Out => false,
        }
    }
    /// Whether the item has payments (a line «витрачання» of form № 3).
    pub fn has_out(self) -> bool {
        match self {
            CashFlowDirection::Out | CashFlowDirection::Both => true,
            CashFlowDirection::In => false,
        }
    }
}

/// The kind of activity of the cash flow statement (НП(С)БО 1, форма № 3, розд. I–III): of a
/// cash flow item (`cash_flow_item.activity`) and of a contract (`contract.activity`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CashFlowActivity {
    #[value(code = "OPERATING", label = "Операційна")]
    Operating,
    #[value(code = "INVESTING", label = "Інвестиційна")]
    Investing,
    #[value(code = "FINANCING", label = "Фінансова")]
    Financing,
}

impl CashFlowActivity {
    /// The kind of activity in the messages («за видом діяльності «інвестиційна»»).
    fn lower_label(self) -> &'static str {
        match self {
            CashFlowActivity::Operating => "операційна",
            CashFlowActivity::Investing => "інвестиційна",
            CashFlowActivity::Financing => "фінансова",
        }
    }
}

/// The nature of a movement (`cash_flow_item.kind`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CashFlowKind {
    #[value(code = "FLOW", label = "Рух коштів (потрапляє у звіт)")]
    Flow,
    #[value(
        code = "INTERNAL",
        label = "Внутрішнє переміщення коштів (не потрапляє у звіт)"
    )]
    Internal,
    #[value(code = "FX", label = "Вплив зміни валютних курсів (рядок 3410)")]
    Fx,
}

/// The card of a cash flow item (`cash_flow_item.data`): its lines of form № 3.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct CashFlowItemData {
    #[field(label = "Напрям", default_value(json!("BOTH")), summary)]
    pub direction: Option<CashFlowDirection>,
    #[field(label = "Вид діяльності", default_value(json!("OPERATING")))]
    pub activity: Option<CashFlowActivity>,
    #[field(label = "Характер руху", default_value(json!("FLOW")))]
    pub kind: Option<CashFlowKind>,
    #[field(
        label = "Рядок форми № 3 для надходження",
        hint = "Код рядка, наприклад 3000",
        semantic(FieldSemantic::Code)
    )]
    pub f3_line_in: Option<String>,
    #[field(
        label = "Рядок форми № 3 для витрачання",
        hint = "Код рядка, наприклад 3100",
        semantic(FieldSemantic::Code)
    )]
    pub f3_line_out: Option<String>,
    #[field(
        label = "Рядок «у тому числі»",
        hint = "3006, 3011, 3116, 3117 або 3118"
    )]
    pub memo: Option<String>,
}
crate::typed_catalog!(CashFlowItem => CashFlowItemData);

/// Lines of form № 3 (direct method, НП(С)БО 1, додаток 3) by activity and direction.
pub const F3_LINES_IN: &[(CashFlowActivity, &[&str])] = &[
    (
        CashFlowActivity::Operating,
        &[
            "3000", "3005", "3010", "3015", "3020", "3025", "3035", "3040", "3045", "3050", "3055",
            "3095",
        ],
    ),
    (
        CashFlowActivity::Investing,
        &[
            "3200", "3205", "3215", "3220", "3225", "3230", "3235", "3250",
        ],
    ),
    (
        CashFlowActivity::Financing,
        &["3300", "3305", "3310", "3340"],
    ),
];

/// Outflow lines of form № 3 by activity.
pub const F3_LINES_OUT: &[(CashFlowActivity, &[&str])] = &[
    (
        CashFlowActivity::Operating,
        &[
            "3100", "3105", "3110", "3115", "3135", "3140", "3145", "3150", "3155", "3190",
        ],
    ),
    (
        CashFlowActivity::Investing,
        &["3255", "3260", "3270", "3275", "3280", "3290"],
    ),
    (
        CashFlowActivity::Financing,
        &[
            "3345", "3350", "3355", "3360", "3365", "3370", "3375", "3390",
        ],
    ),
];

/// «У тому числі» lines of form № 3 and the line each of them details.
pub const F3_MEMO_LINES: &[(&str, &str)] = &[
    ("3006", "3005"),
    ("3011", "3010"),
    ("3116", "3115"),
    ("3117", "3115"),
    ("3118", "3115"),
];

/// Line of the effect of exchange rate changes (form № 3, рядок 3410).
pub const F3_FX_LINE: &str = "3410";

fn f3_lines(
    table: &[(CashFlowActivity, &'static [&'static str])],
    activity: Option<CashFlowActivity>,
) -> &'static [&'static str] {
    table
        .iter()
        .find(|(a, _)| Some(*a) == activity)
        .map(|(_, l)| *l)
        // saturate: a kind of the item without lines has none to offer
        .unwrap_or(&[])
}

pub(super) struct CashFlowItemCatalog;

impl CatalogType for CashFlowItemCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        CatalogTypeMeta::of(
            <CashFlowItem as Kind>::CODE,
            "Стаття руху грошових коштів",
            "Статті руху грошових коштів",
        )
        .hierarchical()
        // The seeded items are named by codes of the program.
        .internal_codes()
        .data_of::<CashFlowItemData>()
    }
}

/// The invariants of a cash flow item, checked on its structure read as a draft (the platform runs
/// them with the generic card checks, leaving out the values those reject): the lines of form № 3
/// by kind, direction and activity, and the «у тому числі» line.
impl CatalogInvariants for CashFlowItem {
    type Reading = CardDraft<CashFlowItem>;

    fn check(
        card: &Self::Reading,
        _ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        if card.item.is_group {
            return Ok(());
        }
        let f = <CashFlowItemData as FieldSet>::F;
        let d = &card.data;
        // saturate: a blank line of form № 3 is checked as blank (the field's own check reports it)
        let line_in = d.f3_line_in.clone().unwrap_or_default();
        // saturate: a blank line of form № 3 is checked as blank (the field's own check reports it)
        let line_out = d.f3_line_out.clone().unwrap_or_default();
        match d.kind {
            Some(CashFlowKind::Internal) => {
                for (field, v) in [(f.f3_line_in, &line_in), (f.f3_line_out, &line_out)] {
                    if !v.is_empty() {
                        errors.push(data_error(
                            field,
                            "Внутрішнє переміщення коштів не потрапляє у звіт — рядок не заповнюється",
                        ));
                    }
                }
            }
            Some(CashFlowKind::Fx) => {
                for (field, v) in [(f.f3_line_in, &line_in), (f.f3_line_out, &line_out)] {
                    if !v.is_empty() && v != F3_FX_LINE {
                        errors.push(data_error(
                            field,
                            "Вплив зміни валютних курсів відображається лише в рядку 3410",
                        ));
                    }
                }
            }
            Some(CashFlowKind::Flow) | None => {
                let need_in = d.direction.is_some_and(CashFlowDirection::has_in);
                let need_out = d.direction.is_some_and(CashFlowDirection::has_out);
                for (field, v, need, table, what) in [
                    (f.f3_line_in, &line_in, need_in, F3_LINES_IN, "надходження"),
                    (
                        f.f3_line_out,
                        &line_out,
                        need_out,
                        F3_LINES_OUT,
                        "витрачання",
                    ),
                ] {
                    let allowed = f3_lines(table, d.activity);
                    if v.is_empty() {
                        if need {
                            errors.push(data_error(
                                field,
                                format!("Вкажіть рядок форми № 3 для {what}"),
                            ));
                        }
                    } else if !need {
                        errors.push(data_error(
                            field,
                            format!("Стаття не має напряму «{what}» — рядок не заповнюється"),
                        ));
                    } else if !allowed.contains(&v.as_str()) {
                        errors.push(data_error(
                            field,
                            format!(
                                "Рядок {v} не належить до {what} за видом діяльності «{}»; допустимі: {}",
                                d.activity
                                    // saturate: an item without an activity is operating (НП(С)БО
                                    // 1, the default of the card)
                                    .unwrap_or(CashFlowActivity::Operating)
                                    .lower_label(),
                                allowed.join(", ")
                            ),
                        ));
                    }
                }
            }
        }
        if let Some(memo) = d.memo.as_deref() {
            match F3_MEMO_LINES.iter().find(|(m, _)| *m == memo) {
                None => errors.push(data_error(
                    f.memo,
                    "Рядок «у тому числі» — 3006, 3011, 3116, 3117 або 3118",
                )),
                Some((_, base)) if line_in != *base && line_out != *base => {
                    errors.push(data_error(
                        f.memo,
                        format!(
                            "Рядок {memo} деталізує рядок {base} — вкажіть його як рядок статті"
                        ),
                    ))
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// `(code, name, direction, activity, kind, f3LineIn, f3LineOut, memo)` of the mandatory set
/// of cash flow items.
type CashFlowSeed = (
    &'static str,
    &'static str,
    CashFlowDirection,
    CashFlowActivity,
    CashFlowKind,
    &'static str,
    &'static str,
    &'static str,
);

pub(super) const CASH_FLOW_ITEMS: &[CashFlowSeed] = &[
    (
        "customer_receipts",
        "Надходження від реалізації",
        CashFlowDirection::In,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "3000",
        "",
        "",
    ),
    (
        "tax_refunds",
        "Повернення податків і зборів",
        CashFlowDirection::In,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "3005",
        "",
        "",
    ),
    (
        "target_financing",
        "Цільове фінансування",
        CashFlowDirection::In,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "3010",
        "",
        "",
    ),
    (
        "subsidies",
        "Субсидії, дотації (цільове фінансування)",
        CashFlowDirection::In,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "3010",
        "",
        "3011",
    ),
    (
        "advances_received",
        "Надходження авансів від покупців",
        CashFlowDirection::In,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "3015",
        "",
        "",
    ),
    (
        "advance_refunds_received",
        "Надходження від повернення авансів",
        CashFlowDirection::In,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "3020",
        "",
        "",
    ),
    (
        "interest_on_balances",
        "Надходження від відсотків за залишками коштів на поточних рахунках",
        CashFlowDirection::In,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "3025",
        "",
        "",
    ),
    (
        "penalties_received",
        "Надходження від боржників неустойки (штрафів, пені)",
        CashFlowDirection::In,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "3035",
        "",
        "",
    ),
    (
        "operating_lease_receipts",
        "Надходження від операційної оренди",
        CashFlowDirection::In,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "3040",
        "",
        "",
    ),
    (
        "royalties_received",
        "Надходження від отримання роялті, авторських винагород",
        CashFlowDirection::In,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "3045",
        "",
        "",
    ),
    (
        "insurance_premiums",
        "Надходження від страхових премій",
        CashFlowDirection::In,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "3050",
        "",
        "",
    ),
    (
        "fin_loans_repaid",
        "Надходження фінансових установ від повернення позик",
        CashFlowDirection::In,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "3055",
        "",
        "",
    ),
    (
        "other_operating_in",
        "Інші надходження",
        CashFlowDirection::In,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "3095",
        "",
        "",
    ),
    (
        "supplier_payments",
        "Оплата постачальникам",
        CashFlowDirection::Out,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "",
        "3100",
        "",
    ),
    (
        "salary",
        "Виплата заробітної плати",
        CashFlowDirection::Out,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "",
        "3105",
        "",
    ),
    (
        "social_contributions",
        "Витрачання на оплату відрахувань на соціальні заходи",
        CashFlowDirection::Out,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "",
        "3110",
        "",
    ),
    (
        "taxes",
        "Сплата податків і зборів",
        CashFlowDirection::Out,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "",
        "3115",
        "",
    ),
    (
        "advances_paid",
        "Витрачання на оплату авансів",
        CashFlowDirection::Out,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "",
        "3135",
        "",
    ),
    (
        "advance_refunds_paid",
        "Витрачання на оплату повернення авансів",
        CashFlowDirection::Out,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "",
        "3140",
        "",
    ),
    (
        "target_contributions_paid",
        "Витрачання на оплату цільових внесків",
        CashFlowDirection::Out,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "",
        "3145",
        "",
    ),
    (
        "insurance_payments",
        "Витрачання на оплату зобов'язань за страховими контрактами",
        CashFlowDirection::Out,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "",
        "3150",
        "",
    ),
    (
        "fin_loans_given",
        "Витрачання фінансових установ на надання позик",
        CashFlowDirection::Out,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "",
        "3155",
        "",
    ),
    (
        "bank_fees",
        "Банківські комісії",
        CashFlowDirection::Out,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "",
        "3100",
        "",
    ),
    (
        "accountable",
        "Видача і повернення підзвітних сум",
        CashFlowDirection::Both,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "3095",
        "3190",
        "",
    ),
    (
        "other_operating_out",
        "Інше витрачання",
        CashFlowDirection::Out,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "",
        "3190",
        "",
    ),
    (
        "fin_investments_sale",
        "Надходження від реалізації фінансових інвестицій",
        CashFlowDirection::In,
        CashFlowActivity::Investing,
        CashFlowKind::Flow,
        "3200",
        "",
        "",
    ),
    (
        "noncurrent_sale",
        "Надходження від реалізації необоротних активів",
        CashFlowDirection::In,
        CashFlowActivity::Investing,
        CashFlowKind::Flow,
        "3205",
        "",
        "",
    ),
    (
        "interest_received",
        "Надходження від отриманих відсотків",
        CashFlowDirection::In,
        CashFlowActivity::Investing,
        CashFlowKind::Flow,
        "3215",
        "",
        "",
    ),
    (
        "dividends_received",
        "Надходження від отриманих дивідендів",
        CashFlowDirection::In,
        CashFlowActivity::Investing,
        CashFlowKind::Flow,
        "3220",
        "",
        "",
    ),
    (
        "derivatives_in",
        "Надходження від деривативів",
        CashFlowDirection::In,
        CashFlowActivity::Investing,
        CashFlowKind::Flow,
        "3225",
        "",
        "",
    ),
    (
        "loans_repaid_to_us",
        "Надходження від погашення позик",
        CashFlowDirection::In,
        CashFlowActivity::Investing,
        CashFlowKind::Flow,
        "3230",
        "",
        "",
    ),
    (
        "subsidiary_disposal",
        "Надходження від вибуття дочірнього підприємства та іншої господарської одиниці",
        CashFlowDirection::In,
        CashFlowActivity::Investing,
        CashFlowKind::Flow,
        "3235",
        "",
        "",
    ),
    (
        "other_investing_in",
        "Інші надходження (інвестиційна діяльність)",
        CashFlowDirection::In,
        CashFlowActivity::Investing,
        CashFlowKind::Flow,
        "3250",
        "",
        "",
    ),
    (
        "fin_investments_purchase",
        "Витрачання на придбання фінансових інвестицій",
        CashFlowDirection::Out,
        CashFlowActivity::Investing,
        CashFlowKind::Flow,
        "",
        "3255",
        "",
    ),
    (
        "noncurrent_purchase",
        "Витрачання на придбання необоротних активів",
        CashFlowDirection::Out,
        CashFlowActivity::Investing,
        CashFlowKind::Flow,
        "",
        "3260",
        "",
    ),
    (
        "derivatives_out",
        "Виплати за деривативами",
        CashFlowDirection::Out,
        CashFlowActivity::Investing,
        CashFlowKind::Flow,
        "",
        "3270",
        "",
    ),
    (
        "loans_given",
        "Витрачання на надання позик",
        CashFlowDirection::Out,
        CashFlowActivity::Investing,
        CashFlowKind::Flow,
        "",
        "3275",
        "",
    ),
    (
        "subsidiary_acquisition",
        "Витрачання на придбання дочірнього підприємства та іншої господарської одиниці",
        CashFlowDirection::Out,
        CashFlowActivity::Investing,
        CashFlowKind::Flow,
        "",
        "3280",
        "",
    ),
    (
        "other_investing_out",
        "Інші платежі (інвестиційна діяльність)",
        CashFlowDirection::Out,
        CashFlowActivity::Investing,
        CashFlowKind::Flow,
        "",
        "3290",
        "",
    ),
    (
        "equity_received",
        "Надходження від власного капіталу",
        CashFlowDirection::In,
        CashFlowActivity::Financing,
        CashFlowKind::Flow,
        "3300",
        "",
        "",
    ),
    (
        "borrowings_received",
        "Надходження від отримання позик",
        CashFlowDirection::In,
        CashFlowActivity::Financing,
        CashFlowKind::Flow,
        "3305",
        "",
        "",
    ),
    (
        "subsidiary_stake_sale",
        "Надходження від продажу частки в дочірньому підприємстві",
        CashFlowDirection::In,
        CashFlowActivity::Financing,
        CashFlowKind::Flow,
        "3310",
        "",
        "",
    ),
    (
        "other_financing_in",
        "Інші надходження (фінансова діяльність)",
        CashFlowDirection::In,
        CashFlowActivity::Financing,
        CashFlowKind::Flow,
        "3340",
        "",
        "",
    ),
    (
        "own_shares_buyback",
        "Витрачання на викуп власних акцій",
        CashFlowDirection::Out,
        CashFlowActivity::Financing,
        CashFlowKind::Flow,
        "",
        "3345",
        "",
    ),
    (
        "borrowings_repaid",
        "Витрачання на погашення позик",
        CashFlowDirection::Out,
        CashFlowActivity::Financing,
        CashFlowKind::Flow,
        "",
        "3350",
        "",
    ),
    (
        "dividends_paid",
        "Витрачання на сплату дивідендів",
        CashFlowDirection::Out,
        CashFlowActivity::Financing,
        CashFlowKind::Flow,
        "",
        "3355",
        "",
    ),
    (
        "interest_paid",
        "Витрачання на сплату відсотків",
        CashFlowDirection::Out,
        CashFlowActivity::Financing,
        CashFlowKind::Flow,
        "",
        "3360",
        "",
    ),
    (
        "finance_lease_paid",
        "Витрачання на сплату заборгованості з фінансової оренди",
        CashFlowDirection::Out,
        CashFlowActivity::Financing,
        CashFlowKind::Flow,
        "",
        "3365",
        "",
    ),
    (
        "subsidiary_stake_purchase",
        "Витрачання на придбання частки в дочірньому підприємстві",
        CashFlowDirection::Out,
        CashFlowActivity::Financing,
        CashFlowKind::Flow,
        "",
        "3370",
        "",
    ),
    (
        "nci_payments",
        "Витрачання на виплати неконтрольованим часткам у дочірніх підприємствах",
        CashFlowDirection::Out,
        CashFlowActivity::Financing,
        CashFlowKind::Flow,
        "",
        "3375",
        "",
    ),
    (
        "other_financing_out",
        "Інші платежі (фінансова діяльність)",
        CashFlowDirection::Out,
        CashFlowActivity::Financing,
        CashFlowKind::Flow,
        "",
        "3390",
        "",
    ),
    (
        "own_transfers",
        "Перекази між власними рахунками",
        CashFlowDirection::Both,
        CashFlowActivity::Operating,
        CashFlowKind::Internal,
        "",
        "",
        "",
    ),
    (
        "currency_exchange",
        "Купівля і продаж валюти",
        CashFlowDirection::Both,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "3095",
        "3190",
        "",
    ),
    (
        "fx_revaluation",
        "Вплив зміни валютних курсів",
        CashFlowDirection::Both,
        CashFlowActivity::Operating,
        CashFlowKind::Fx,
        "3410",
        "3410",
        "",
    ),
    (
        "loans",
        "Кредити та позики",
        CashFlowDirection::Both,
        CashFlowActivity::Financing,
        CashFlowKind::Flow,
        "3305",
        "3350",
        "",
    ),
    (
        "assets",
        "Придбання і продаж необоротних активів",
        CashFlowDirection::Both,
        CashFlowActivity::Investing,
        CashFlowKind::Flow,
        "3205",
        "3260",
        "",
    ),
    (
        "other",
        "Інші надходження і витрачання",
        CashFlowDirection::Both,
        CashFlowActivity::Operating,
        CashFlowKind::Flow,
        "3095",
        "3190",
        "",
    ),
];

pub(super) fn cash_flow_data(row: &CashFlowSeed) -> Value {
    let (_, _, direction, activity, kind, line_in, line_out, memo) = *row;
    let filled = |s: &str| (!s.is_empty()).then(|| s.to_string());
    let mut m = Row::new();
    CashFlowItemData {
        direction: Some(direction),
        activity: Some(activity),
        kind: Some(kind),
        f3_line_in: filled(line_in),
        f3_line_out: filled(line_out),
        memo: filled(memo),
    }
    .write(&mut m);
    Value::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cash_flow_seed_is_consistent() {
        let mut seen = std::collections::HashSet::new();
        for row in CASH_FLOW_ITEMS {
            assert!(seen.insert(row.0), "duplicate {}", row.0);
            let (_, _, direction, activity, kind, line_in, line_out, _) = *row;
            if kind == CashFlowKind::Flow {
                if direction.has_in() {
                    assert!(
                        f3_lines(F3_LINES_IN, Some(activity)).contains(&line_in),
                        "{}",
                        row.0
                    );
                }
                if direction.has_out() {
                    assert!(
                        f3_lines(F3_LINES_OUT, Some(activity)).contains(&line_out),
                        "{}",
                        row.0
                    );
                }
            }
        }
        // Every code that earlier versions seeded is still seeded.
        for code in [
            "customer_receipts",
            "advances_received",
            "supplier_payments",
            "salary",
            "taxes",
            "bank_fees",
            "accountable",
            "currency_exchange",
            "own_transfers",
            "loans",
            "assets",
            "other",
        ] {
            assert!(seen.contains(code), "{code}");
        }
    }
}
