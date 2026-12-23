//! J0200126 «Податкова декларація з податку на додану вартість» with the annexes (наказ Мінфіну від
//! 28.01.2016 № 21 у ред. наказу від 09.08.2024 № 400, з періоду жовтень 2024):
//!
//! * the lines of `crate::vat_return::queries::declaration` in whole hryvnias by their tags
//!   (`R11GA`, `R11GB` …); `HD1`, `HD2`, `HD3`, `HD4` mark the annexes; line 16.2 with the table
//!   «Дані уточнюючих розрахунків» (`T2RXXXXG1D` … `T2RXXXXG4`, `R220G4`);
//! * Д1 (J0200526): table 1.1 holds the tax invoices included in the liabilities and not registered
//!   in ЄРПН on the filing day; table 2.1 the registered incoming tax invoices of lines 10.1–10.3
//!   by supplier (ІПН) and the month of drawing up, with kopecks, the totals in whole hryvnias
//!   equal to lines 10.1–10.3; table 2.2 the incoming adjustments of line 14 by supplier (графа 3.1
//!   is the month of the corrected tax invoice; the month of the adjustment has a separate column)
//!   and the decreases of line 15 without a registered adjustment (графа 3.4 is the month of the
//!   return, the other document; ЗІР 101.13 № 43615). An adjustment whose decrease line 15 of an
//!   earlier period made is not shown;
//! * Д2 (J0215226) when line 19 is filled: table 1 holds the negative value by period of origin,
//!   supplier and period of drawing up (`crate::vat_return::domain::layers`, «(перевірити)» the
//!   order); columns 8 and 9 are lines 20.1 and 20.2;
//! * Д3 (J0299826) when line 20.2 is filled: пп. «а» (line 20.2.1, the IBAN of the bank account)
//!   and table 1 of пп. «б» (line 20.2.2: КБК, account of the Treasury, sum);
//! * Д5 (J0215726) when ст. 199 ПКУ is applied in the year: table 1 holds the share of the year in
//!   December and of the first period of п. 199.3, table 2 the annual recalculation
//!   (`crate::vat_return::share_recalc`);
//! * Д6 (J0215826) when the month has a posted application with a complaint of п. 201.10 ПКУ
//!   (`crate::vat_return::complaint`);
//! * Д4 (J0299326) when line 5 is filled (Порядок № 21, розд. V п. 3 пп. 6): table 1 holds, by the
//!   norm and the name of the operation, the supplies that are not an object of VAT (table 1.1) and
//!   those whose place of supply is outside the customs territory (table 1.2, «(перевірити)» its
//!   columns against the paper form), `R01G4` = т. 1.1 + т. 1.2; table 2 holds the exempt supplies
//!   by the code of the benefit, where a code that is not a VAT code of the handbook (1406…)
//!   becomes the conditional 99999999.
//!
//! The table columns of Д1 т. 1.1 and т. 2.2 and of Д4 follow the order of the XSD (обсяг, then the
//! VAT at 20 / 7 / 14 %, then the total): «(перевірити)» against the paper form.

use std::collections::{BTreeMap, BTreeSet};

use chrono::Datelike;
use engine::ModuleBuilder;
use engine::prelude::*;
use engine::tax_profile::VatReturnPeriod;
use engine::typed::{Ref, TypedRow};
use regforms::forms::{
    Column, Dec0, Dec2, FormCode, Int, J0200126, J0200126Code, J0200526, J0200526Code, J0215226,
    J0215226Code, J0215726, J0215726Code, J0215826Code, J0299326, J0299326Code, J0299826,
    J0299826Code,
};
use regforms::{Check, FieldSpec, FillRequest, Filled, FormData, FormPackage};

use crate::vat_return::domain::lines::*;

use crate::domain::rows::sums_by_rate;
use crate::invoices::documents::incoming_tax_invoice as incoming_invoice;
use crate::invoices::documents::numbering;
use crate::invoices::documents::rows::ROWS;
use crate::invoices::documents::{INCOMING, INCOMING_ADJUSTMENT};
use crate::vat_return::queries::declaration::{self, Declaration, round};

pub const FORM: &str = "J0200126";

/// Form codes of the package, the return and its annexes Д1–Д6: the forms of a legal entity (J…)
/// and of an individual (F…) have the same structures (`regforms::forms`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Codes {
    pub form: J0200126Code,
    pub d1: J0200526Code,
    pub d2: J0215226Code,
    pub d3: J0299826Code,
    pub d4: J0299326Code,
    pub d5: J0215726Code,
    pub d6: J0215826Code,
}

/// A legal entity.
pub const J: Codes = Codes {
    form: J0200126Code::J0200126,
    d1: J0200526Code::J0200526,
    d2: J0215226Code::J0215226,
    d3: J0299826Code::J0299826,
    d4: J0299326Code::J0299326,
    d5: J0215726Code::J0215726,
    d6: J0215826Code::J0215826,
};

/// An individual who is a VAT payer (Д1 F0200426 has `C_DOC_SUB` 004).
pub const F: Codes = Codes {
    form: J0200126Code::F0200126,
    d1: J0200526Code::F0200426,
    d2: J0215226Code::F0215226,
    d3: J0299826Code::F0299826,
    d4: J0299326Code::F0299326,
    d5: J0215726Code::F0215726,
    d6: J0215826Code::F0215826,
};

/// The package codes for a main form (the return or the clarifying calculation): F… for an
/// individual, J… for a legal entity.
pub fn codes_of(form: &str) -> Codes {
    if form.starts_with('F') { F } else { J }
}

/// The package: the return and its annexes, the arithmetic of the form.
pub fn package_of(c: &Codes) -> FormPackage {
    let code = c.form.as_str();
    let mut pkg = crate::invoices::regforms::filed_by_vat_payers(FormPackage::new(code), code)
        .title("Податкова декларація з податку на додану вартість")
        .norm("Наказ Мінфіну від 28.01.2016 № 21 у ред. наказу від 09.08.2024 № 400; ст. 200, 201, 202, пп. 49.18.1, 49.18.2 ПКУ")
        // A month (п. 202.1 ПКУ) or the quarter of a ФОП that chose it (п. 202.3 ПКУ, Закон
        // № 5064-IX): the organization files the kind of its period only.
        .periods(&[regforms::InYear::Month, regforms::InYear::Quarter])
        .filed_for(super::period::files_period)
        .valid_from(kernel::period!(2024, 10))
        // For the reporting calendar: the VAT of the return is paid within the п. 57.1 period after
        // the last day of its filing (п. 203.2 ПКУ), and the amount of the return is in whole
        // hryvnias (Порядок № 21 розд. III п. 4).
        .pays_in_whole_hryvnias(engine::kinds::Tax::VAT, regforms::PayTerm::AfterFiling)
        .annex(c.d1.as_str())
        .annex(c.d2.as_str())
        .annex(c.d3.as_str())
        .annex(c.d4.as_str())
        .annex(c.d5.as_str())
        .annex(c.d6.as_str());
    for def in declaration::LINES {
        for tag in [def.tag_base, def.tag_vat].into_iter().flatten() {
            pkg = pkg.field(FieldSpec::new(tag.name(), def.line.as_str(), def.label));
        }
    }
    // The flags of the annexes and the table «Дані уточнюючих розрахунків» ([`put_routed`]): the
    // names of its columns follow their meaning and are to be checked against the paper form
    // («(перевірити)»).
    for (mark, line, annex) in [
        (J0200126::HD1, "Д1", c.d1.as_str()),
        (J0200126::HD2, "Д2", c.d2.as_str()),
        (J0200126::HD3, "Д3", c.d3.as_str()),
        (J0200126::HD4, "Д4", c.d4.as_str()),
        (J0200126::HD5, "Д5", c.d5.as_str()),
        (J0200126::HD6, "Д6", c.d6.as_str()),
    ] {
        // saturate: the package of the return names its annexes by embedded forms only
        let title = regforms::schemas::embedded(annex).map_or("", |e| e.title);
        pkg = pkg.field(FieldSpec::of(mark, line, title));
    }
    let pkg = pkg
        .table(
            regforms::TableSpec::new("2", "Дані уточнюючих розрахунків").columns(&[
                (J0200126::T2RXXXXG1D.name(), "1", "Дата подання"),
                (J0200126::T2RXXXXG2.name(), "2", "Реєстраційний номер"),
                (
                    J0200126::T2RXXXXG31.name(),
                    "3.1",
                    "Період, що уточнюється: місяць",
                ),
                (
                    J0200126::T2RXXXXG32.name(),
                    "3.2",
                    "Період, що уточнюється: рік",
                ),
                (
                    J0200126::T2RXXXXG4.name(),
                    "4",
                    "Сума, що враховується в рядку 16.2",
                ),
            ]),
        )
        .field(FieldSpec::of(
            J0200126::R220G4,
            "16.2",
            "Дані уточнюючих розрахунків, усього",
        ));
    let d1 = c.d1.as_str();
    let d2 = c.d2.as_str();
    let d3 = c.d3.as_str();
    pkg.check(Check::new(
        "R90GB = R11GB + R12GB + R13GB + R231GB + R232GB + R233GB + R41GB + R411GB + R42GB + R421GB + R43GB + R431GB + R61GB + R62GB + R71GB + R722GB + R723GB + R80GB",
        "Рядок 9 = сума рядків податкових зобов'язань колонки Б",
    ))
    .check(Check::new(
        "R160GB = R161GB + R162GB + R163GB",
        "Рядок 16 = рядки 16.1 + 16.2 + 16.3",
    ))
    .check(Check::new(
        "R170GB = R101GB + R102GB + R103GB + R111GB + R112GB + R113GB + R120GB + R131GB + R132GB + R140GB + R150GB + R160GB",
        "Рядок 17 = сума рядків податкового кредиту колонки Б",
    ))
    .check(Check::new(
        "R180GB = max(0, R90GB - R170GB)",
        "Рядок 18 = рядок 9 − рядок 17, якщо різниця додатна",
    ))
    .check(Check::new(
        "R190GB = max(0, R170GB - R90GB)",
        "Рядок 19 = рядок 17 − рядок 9, якщо різниця додатна",
    ))
    .check(Check::new(
        "R200GB = R190GB - R191GB",
        "Рядок 20 = рядок 19 − рядок 19.1",
    ))
    .check(Check::new(
        "R202GB = R2021GB + R2022GB",
        "Рядок 20.2 = рядки 20.2.1 + 20.2.2",
    ))
    .check(Check::new(
        "R203GB = R200GB - R201GB - R202GB",
        "Рядок 20.3 = рядок 20 − рядок 20.1 − рядок 20.2",
    ))
    .check(Check::new(
        "R210GB = R191GB + R203GB",
        "Рядок 21 = рядок 19.1 + рядок 20.3",
    ))
    .check(Check::new(
        "R220G4 = R162GB",
        "Таблиця «Дані уточнюючих розрахунків»: усього = рядок 16.2",
    ))
    .check(Check::new(
        &format!("{d1}.R021G6 = R101GA + R102GA + R103GA"),
        "Додаток 1, т. 2.1, усього обсяг = рядки 10.1–10.3 колонка А",
    ))
    .check(Check::new(
        &format!("{d1}.R021G10 = R101GB + R102GB + R103GB"),
        "Додаток 1, т. 2.1, усього ПДВ = рядки 10.1–10.3 колонка Б",
    ))
    .check(Check::new(
        &format!("{d1}.R022G8 = R140GB"),
        "Додаток 1, т. 2.2, «переноситься до рядка 14», ПДВ = рядок 14 колонка Б",
    ))
    .check(Check::new(
        &format!("{d1}.R0220G8 = R150GB"),
        "Додаток 1, т. 2.2, «переноситься до рядка 15», ПДВ = рядок 15 колонка Б",
    ))
    .check(Check::new(
        &format!("{d2}.R01G6 = R190GB"),
        "Додаток 2, т. 1, усього графа 6 = рядок 19",
    ))
    .check(Check::new(
        &format!("{d2}.R01G8 = R201GB"),
        "Додаток 2, т. 1, усього графа 8 = рядок 20.1",
    ))
    .check(Check::new(
        &format!("{d2}.R01G9 = R202GB"),
        "Додаток 2, т. 1, усього графа 9 = рядок 20.2",
    ))
    .check(Check::new(
        &format!("{d2}.R01G10 = R210GB"),
        "Додаток 2, т. 1, усього графа 10 = рядок 21",
    ))
    .check(Check::new(
        &format!("{d3}.R0304G2 = R2021GB"),
        "Додаток 3, пп. «а» = рядок 20.2.1",
    ))
    .check(Check::new(
        &format!("{d3}.R05G4 = R2022GB"),
        "Додаток 3, пп. «б» = рядок 20.2.2",
    ))
}

/// The package of a legal entity.
pub fn package() -> FormPackage {
    package_of(&J)
}

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<regforms::RegForms>(regforms::registry::form(package_of(&J), fill));
    m.contribute::<regforms::RegForms>(regforms::registry::form(package_of(&F), fill));
}

/// Rounds to whole hryvnias for a `DGdecimal0` cell: «Усі показники у податковій звітності
/// проставляються у гривнях без копійок з відповідним округленням за загальновстановленими
/// правилами» (п. 4 розд. III Порядку № 21), half away from zero ([`Dec0::round_uah`],
/// `regforms::round_uah`). The amounts arrive here already rounded ([`round`]; checked for the
/// lines, their sums and the totals of the annexes); the rule is stated for any that does not.
fn uah(a: Amount) -> Dec0 {
    Dec0::round_uah(a.decimal())
}

/// [`uah`] of a non-zero amount: a zero is not written.
fn uah_cell(a: Amount) -> Option<Dec0> {
    (!a.is_zero()).then(|| uah(a))
}

/// A non-zero amount in a column `DGdecimal2` (a zero is not written).
fn put_amount(column: &mut Column<Dec2>, row: u32, a: Amount) {
    if !a.is_zero() {
        column.set(row, a);
    }
}

/// Builds the return for the request (`params.seaAmount` replaces the amount of п. 200¹.3 ПКУ). The
/// period of the request must be the organization's reporting period: a quarter for a monthly
/// payer, or a month for a ФОП with a quarterly period, is rejected with an error that names the
/// period to use.
pub fn declaration_of(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Declaration> {
    let period = req.period.end();
    let sea = match req.params.get("seaAmount") {
        Some(Value::Null) | None => None,
        Some(v) => Some(
            v.as_str()
                .map(str::to_string)
                .unwrap_or_else(|| v.to_string())
                .parse::<Amount>()
                .map_err(|_| Error::field("params.seaAmount", "Сума за п. 200¹.3 ПКУ — число"))?,
        ),
    };
    let decl = declaration::build(ctx, &req.org, period, sea)?;
    super::period::check_kind(req.period, &decl)?;
    Ok(decl)
}

/// Writes the lines of a return in whole hryvnias by the tags of their columns ([`LINES`];
/// zeros are not written).
pub fn put_lines(d: &mut FormData, decl: &Declaration) {
    for l in &decl.lines {
        if l.code == L19_1.as_str() && decl.negative.is_zero() {
            continue;
        }
        let Some(def) = LINES.iter().find(|def| def.line.as_str() == l.code) else {
            continue;
        };
        for (tag, amount) in [(def.tag_base, l.base), (def.tag_vat, l.vat)] {
            if let Some(tag) = tag
                && let Some(v) = uah_cell(amount)
            {
                d.put(tag, v);
            }
        }
    }
}

/// The values of the return and its annexes.
pub fn fill(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    crate::invoices::regforms::require_legal_entity(req)?;
    let c = codes_of(&req.form);
    let decl = declaration_of(ctx, req)?;
    let period = decl.period;
    let span = decl.span;
    let mut main = J0200126::new();
    if span.kind() == engine::tax_profile::VatPeriodKind::Quarter {
        main.HZM = Some(super::period::quarter_month(period));
    }
    // Checks that the return equals the month's turnovers of 641 (ПДВ), with the registry rule run
    // at the filing gate (`vat.declaration_matches_ledger`, a single check). A mismatch is a
    // warning the accountant confirms before the export; the errors of the file are those of its
    // XSD, its arithmetic and its details.
    let ledger = crate::vat_return::rules::filing_problems(ctx, &req.org, period)?;
    let mut filled_annexes = Vec::new();
    // Collects the notices of the file itself, each with its code from the catalogue.
    let mut notices: Vec<engine::notice::Notice> = Vec::new();
    // The form of the return is monthly (Порядок № 21 розд. II п. 1; XSD version 26 has only HZM in
    // the body; реєстр електронних форм ДПС says «місяць»). A quarterly form for a ФОП (п. 202.3
    // ПКУ) is not approved yet, so the old form stays in force (п. 46.6 абз. 2 ПКУ). The file for a
    // quarter is built on it, and the accountant is warned that the DPS may not accept it.
    super::period::warn_quarter_form(&span, &mut notices);
    // Table «Дані уточнюючих розрахунків» (Порядок № 21 розд. V п. 4 пп. 5).
    put_routed(&mut main, &decl, &mut notices);
    if decl.annexes.iter().any(|a| a == "D1") {
        main.HD1 = true;
        // Takes the registration status of table 1.1 on the filing day, which is the date of the
        // file (`HFILL` = `req.today`), not the deadline of the return (Порядок № 21, розд. V п. 3
        // пп. 2, the last paragraph).
        filled_annexes.push(annex_d1(ctx, req, &decl.lines, &span, c.d1, req.today)?);
    }
    if decl.annexes.iter().any(|a| a == "D2") {
        main.HD2 = true;
        filled_annexes.push(annex_d2(&decl, c.d2, &req.taxpayer.ipn));
    }
    if decl.annexes.iter().any(|a| a == "D3") {
        main.HD3 = true;
        filled_annexes.push(annex_d3(ctx, &decl.settings, &decl.lines, period, c.d3)?);
    }
    if decl.annexes.iter().any(|a| a == "D4") {
        main.HD4 = true;
        filled_annexes.push(annex_d4(ctx, req, &span, c.d4, &mut notices)?);
    }
    if decl.annexes.iter().any(|a| a == "D5")
        && let Some(d5) = crate::vat_return::share_recalc::d5_of(ctx, &req.org, period)?
    {
        main.HD5 = true;
        filled_annexes.push(annex_d5(&d5, c.d5)?);
    }
    if decl.annexes.iter().any(|a| a == "D6") {
        main.HD6 = true;
        filled_annexes.push(super::d6_complaints::annex_d6(ctx, &req.org, &span, c.d6)?);
    }
    super::period::put_quarter_month(&span, period, &mut filled_annexes);
    let mut d = main.into_data(c.form);
    put_lines(&mut d, &decl);
    let mut filled = Filled::new(d);
    for a in filled_annexes {
        filled = filled.annex(a);
    }
    // Adds the remarks of the return, with their codes. A remark that is an error of the file is
    // given once, as the error. A rejected refund is among the remarks:
    // `vat.refund_above_available` is an error of the data that blocks the export, found by the
    // same function as for the return.
    for n in &decl.remarks {
        filled = filled.notice(n.clone());
    }
    // The findings of the rule `vat.declaration_matches_ledger` with the rule code: an error
    // refuses the export, a remark of the outcome INFO is a warning.
    filled = filled.filing(ledger.findings);
    for n in notices {
        filled = filled.notice(n);
    }
    // The mismatch with the books: exported only on the accountant's confirmation.
    for c in ledger.confirm {
        filled = filled.notice(engine::notice::Notice::new(
            crate::rules::VatNotice::DeclarationLedgerMismatch,
            c,
        ));
    }
    Ok(filled)
}

/// Table «Дані уточнюючих розрахунків» and line 16.2.
fn put_routed(f: &mut J0200126, decl: &Declaration, notices: &mut Vec<engine::notice::Notice>) {
    for (n, r) in (1u32..).zip(decl.routed_corrections.iter()) {
        f.T2RXXXXG1D.set(n, r.date);
        match r.dps_reg_number {
            Some(num) => {
                f.T2RXXXXG2.set(n, num);
            }
            None => notices.push(engine::notice::Notice::new(
                crate::rules::VatNotice::CorrectionRegistrationNumberMissing,
                format!(
                    "Уточнюючий розрахунок {} від {}: внесіть реєстраційний номер з квитанції ДПС — він потрібен у таблиці «Дані уточнюючих розрахунків» (рядок 16.2)",
                    r.number,
                    crate::model::rates::ua_date(r.date)
                ),
            )),
        }
        f.T2RXXXXG31.set(n, r.period.month());
        f.T2RXXXXG32.set(n, r.period.year());
        f.T2RXXXXG4.set(n, r.amount);
    }
    if !decl.routed_corrections.is_empty() {
        // saturate: a line missing from the return is zero (the form leaves it blank)
        let total = decl.line(&L16_2).map(|l| l.vat).unwrap_or(Amount::ZERO);
        f.R220G4 = uah_cell(total);
    }
}

/// Д2: table 1 — the rows of the negative value.
pub fn annex_d2(decl: &Declaration, code: J0215226Code, own_ipn: &str) -> FormData {
    let mut f = J0215226::new();
    put_layers(&mut f, &decl.d2, own_ipn);
    // saturate: a line missing from the return is zero (the form leaves it blank)
    let v = |c: &Line| decl.line(c).map(|l| l.vat).unwrap_or(Amount::ZERO);
    f.R01G6 = uah_cell(v(&L19));
    f.R01G8 = uah_cell(v(&L20_1));
    f.R01G9 = uah_cell(v(&L20_2));
    f.R01G10 = uah_cell(v(&L21));
    f.R02G3 = uah_cell(v(&L20) - v(&L20_1));
    f.into_data(code)
}

/// Writes the rows of table 1 of Д2.
pub fn put_layers(
    f: &mut J0215226,
    layers: &[crate::vat_return::domain::layers::Layer],
    own_ipn: &str,
) {
    for (n, l) in (1u32..).zip(layers.iter()) {
        f.T1RXXXXG2.set(n, l.origin.month());
        f.T1RXXXXG3.set(n, l.origin.year());
        f.T1RXXXXG4.set(
            n,
            Int::code(crate::vat_return::domain::layers::file_ipn(l, own_ipn)),
        );
        f.T1RXXXXG51.set(n, l.drawn.month());
        f.T1RXXXXG52.set(n, l.drawn.year());
        put_amount(&mut f.T1RXXXXG6, n, l.amount);
        put_amount(&mut f.T1RXXXXG8, n, l.debt_offset);
        put_amount(&mut f.T1RXXXXG9, n, l.refund);
        put_amount(&mut f.T1RXXXXG10, n, l.carry);
    }
}

/// Д3, the application for the budget refund: пп. «а» (to the bank account, line 20.2.1) and table
/// 1 of пп. «б» (to pay other taxes, line 20.2.2).
pub fn annex_d3(
    ctx: &ReadCtx<'_>,
    s: &crate::vat_return::registers::settings::ReturnSettings,
    lines: &[declaration::DeclLine],
    period: Period,
    code: J0299826Code,
) -> Result<FormData> {
    Ok(d3_of(ctx, s, lines, period)?.into_data(code))
}

/// The structure of Д3 ([`annex_d3`]).
pub fn d3_of(
    ctx: &ReadCtx<'_>,
    s: &crate::vat_return::registers::settings::ReturnSettings,
    lines: &[declaration::DeclLine],
    period: Period,
) -> Result<J0299826> {
    let v = |c: &Line| {
        lines
            .iter()
            .find(|l| l.code == c.as_str())
            .map(|l| l.vat)
            // saturate: a line missing from the return is zero (the form leaves it blank)
            .unwrap_or(Amount::ZERO)
    };
    let mut f = J0299826::new();
    f.R0303G2 = Some(Int::from(period.month()));
    f.R0303G3 = Some(Int::from(period.year()));
    let to_account = v(&L20_2_1);
    if !to_account.is_zero() {
        f.R0304G2 = Some(uah(to_account));
        if let Some(acc) = s.refund_bank_account
            && let Some(item) = ctx.catalog_item_opt(&acc)?
        {
            let iban = item
                .data
                .read(engine::cash::BankAccountData::F.iban)?
                // saturate: a bank account without the IBAN leaves the cell blank
                .unwrap_or_default();
            let iban = iban.trim().to_string();
            if !iban.is_empty() {
                f.R0305G1S = Some(iban);
            }
        }
    }
    let to_taxes = v(&L20_2_2);
    if !to_taxes.is_zero() {
        let mut left = to_taxes;
        for (n, p) in (1u32..).zip(s.refund_payments.iter()) {
            let kbk = ctx
                .catalog_item_opt(&p.tax)?
                .map(|t| t.data.read(engine::core_catalogs::TaxData::F.budget_code))
                .transpose()?
                .flatten()
                .map(|c| c.trim().to_string())
                // saturate: a tax that is not found, or has no budget code, gets no code (blank in
                // Д3)
                .unwrap_or_default();
            if !kbk.is_empty() {
                f.T1RXXXXG2.set(n, Int::code(kbk));
            }
            f.T1RXXXXG3S.set(n, p.treasury_account.as_str());
            let a = round(p.amount).min_of(left);
            left -= a;
            f.T1RXXXXG4.set(n, uah(a));
        }
        f.R05G4 = Some(uah(to_taxes));
    }
    Ok(f)
}

pub(super) fn ipn_of(ctx: &ReadCtx<'_>, cp: Option<Id>) -> Result<String> {
    Ok(match cp {
        Some(id) => ctx
            .catalog_item_opt(&id)?
            .map(|i| i.data.read(engine::core_catalogs::CounterpartyData::F.ipn))
            .transpose()?
            .flatten()
            .map(|s| s.trim().to_string())
            // saturate: a counterparty not found (or without the ІПН) has no ІПН
            .unwrap_or_default(),
        None => String::new(),
    })
}

/// Posted documents of a type dated in a period.
fn documents_of(
    ctx: &ReadCtx<'_>,
    org: &Id,
    span: &VatReturnPeriod,
    doc_type: &str,
) -> Result<Vec<Document>> {
    ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![doc_type.into()]),
        from: Some(span.from()),
        to: Some(span.to()),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })
}

/// `(base, vat 20, vat 7, vat 14)`.
pub(super) type Split = (Amount, Amount, Amount, Amount);
/// A row of Д1 т. 2.1: `(ІПН of the supplier, year, month of drawing up — графа 3, the mark of
/// non-current assets — графа 5)`.
type InvoiceRowKey = (String, i32, u32, bool);
/// A row of Д1 т. 2.2: `(ІПН of the supplier, (year, month) of the corrected tax invoices —
/// графа 3.1, the mark of non-current assets — графа 3.2, (year, month) of the document of the
/// correction — графа 3.3 for an adjustment (line 14), графа 3.4 for another document (line
/// 15))`.
pub(super) type AdjustmentRow = (String, Option<(i32, u32)>, bool, (i32, u32));

/// `(year, month)` of a day.
pub(super) fn year_month(on: Date) -> (i32, u32) {
    (on.year(), on.month())
}

/// Sums the rows of a Д1 table that are marked as non-current assets.
fn assets_total<'a, K: 'a>(
    rows: impl Iterator<Item = (&'a K, &'a Split)>,
    assets: impl Fn(&K) -> bool,
) -> Split {
    rows.filter(|(k, _)| assets(k))
        .fold(Split::default(), |a, (_, v)| {
            (a.0 + v.0, a.1 + v.1, a.2 + v.2, a.3 + v.3)
        })
}

/// A total of non-zero amounts, rounded to whole hryvnias ([`round`]): the zero total is not
/// written, a total under 50 kopecks is written as 0.
fn rounded_cell(a: Amount) -> Option<Dec0> {
    (!a.is_zero()).then(|| uah(round(a)))
}

/// The incoming tax invoices that give a credit in `period`, each with
/// `(base, vat 20, vat 7, vat 14)`, in document order. They come from the `vat.invoices` movements
/// `IN` / `INVOICE` / `OTHER` of the period, from every source: the document and the calculator
/// `vat.input_credit`.
fn credited_in(
    ctx: &ReadCtx<'_>,
    org: &Id,
    span: &VatReturnPeriod,
) -> Result<Vec<(Document, Split)>> {
    let mut by_doc: BTreeMap<Id, Split> = BTreeMap::new();
    for m in ctx.movements(
        &MovementQuery::new(crate::registers::vat_invoices::REGISTER, *org)
            .filter(
                DimFilter::new()
                    .eq("direction", "IN")
                    .eq("kind", "INVOICE")
                    .eq("basis", "OTHER"),
            )
            .after(MomentBound::start_of_day(span.from()))
            .through(MomentBound::end_of_day(span.to())),
    )? {
        let sign = |a: Amount| if m.sign < 0 { -a } else { a };
        let f = crate::registers::vat_invoices::VatInvoiceRecord::F;
        let (base, vat) = (
            sign(m.row.amount(f.base.name())?),
            sign(m.row.amount(f.vat.name())?),
        );
        let e = by_doc.entry(m.recorder_id).or_default();
        // saturate: the register always writes the rate; blank otherwise
        match m.row.dim("rate").unwrap_or_default() {
            "20" => {
                e.0 += base;
                e.1 += vat;
            }
            "7" => {
                e.0 += base;
                e.2 += vat;
            }
            "14" => {
                e.0 += base;
                e.3 += vat;
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for (id, split) in by_doc {
        if let Some(d) = ctx.document_opt(&id)?
            && d.doc_type == INCOMING
        {
            out.push((d, split));
        }
    }
    out.sort_by_key(|(d, _)| d.moment());
    Ok(out)
}

/// Sums `(base, vat 20, vat 7, vat 14)` over the rows of a document.
fn split(doc: &Document) -> Result<Split> {
    let mut out = (Amount::ZERO, Amount::ZERO, Amount::ZERO, Amount::ZERO);
    for (rate, s) in sums_by_rate(doc.rows(ROWS))? {
        match rate.as_str() {
            "20" => {
                out.0 += s.base;
                out.1 += s.vat;
            }
            "7" => {
                out.0 += s.base;
                out.2 += s.vat;
            }
            "14" => {
                out.0 += s.base;
                out.3 += s.vat;
            }
            _ => {}
        }
    }
    Ok(out)
}

/// Builds Д1 of a period. `filing` is the filing day (`HFILL`), on which the registration status of
/// table 1.1 is taken.
pub fn annex_d1(
    ctx: &ReadCtx<'_>,
    req: &FillRequest,
    lines: &[declaration::DeclLine],
    span: &VatReturnPeriod,
    code: J0200526Code,
    filing: Date,
) -> Result<FormData> {
    let mut f = J0200526::new();
    let months = declaration::months_of(span);
    // т. 1.1: issued tax invoices not registered on the filing day
    let mut totals = (Amount::ZERO, Amount::ZERO, Amount::ZERO, Amount::ZERO);
    for (n, doc) in (1u32..).zip(
        super::period::over(&months, |p| {
            declaration::unregistered_invoices(ctx, &req.org, p, filing)
        })?
        .iter(),
    ) {
        let reason = doc.header.text_of(
            "reasonType",
            &ctx.app().doc_field_label(&doc.doc_type, None, "reasonType"),
        )?;
        let (_, buyer) = crate::invoices::regforms::parties(
            ctx,
            &req.org,
            doc.header.get_id("counterparty")?.map(Ref::new),
            &reason,
            doc.date,
            crate::invoices::regforms::Purpose::Xml,
        )?;
        f.T111RXXXXG2.set(
            n,
            Int::code(if buyer.ipn.is_empty() {
                "0".to_string()
            } else {
                buyer.ipn
            }),
        );
        f.T111RXXXXG3D.set(n, doc.date);
        f.T111RXXXXG4S.set(
            n,
            numbering::serial_of(doc)
                .map(|s| s.to_string())
                .unwrap_or_else(|| doc.number.clone()),
        );
        let (b, v20, v7, v14) = split(doc)?;
        put_amount(&mut f.T111RXXXXG6, n, b);
        put_amount(&mut f.T111RXXXXG7, n, v20);
        put_amount(&mut f.T111RXXXXG8, n, v7);
        put_amount(&mut f.T111RXXXXG9, n, v14);
        totals.0 += b;
        totals.1 += v20;
        totals.2 += v7;
        totals.3 += v14;
    }
    f.R0111G6 = rounded_cell(totals.0);
    f.R0111G7 = rounded_cell(totals.1);
    f.R0111G8 = rounded_cell(totals.2);
    f.R0111G9 = rounded_cell(totals.3);
    // Table 2.1 lists registered incoming tax invoices by supplier and month of drawing up, in the
    // period of their tax credit, that is, by the date of the first event (п. 198.2 ПКУ). An
    // invoice registered before the first event of purchases gives its credit, and its row, in the
    // month of that event (`crate::invoices::queries::input_credit`). In графа 5, «ознака
    // здійснення операцій з придбання необоротних активів», the tax invoice of a purchase of
    // non-current assets gets «+» (the footnote ** of the form).
    let mut t21: BTreeMap<InvoiceRowKey, Split> = BTreeMap::new();
    for (doc, (b, v20, v7, v14)) in credited_in(ctx, &req.org, span)? {
        let ipn = ipn_of(ctx, doc.header.get_id("counterparty")?)?;
        let supplied = incoming_invoice::drawn_on(&doc)?;
        if b.is_zero() && v20.is_zero() && v7.is_zero() && v14.is_zero() {
            continue;
        }
        // An invoice with both non-current asset rows and other rows gives two rows of the table,
        // split by the share of the marked rows in its gross (Rounding::Kopeck, with the rest going
        // to the other row) (unverified: the form names no rule for a mixed invoice).
        let mark = incoming_invoice::asset_mark(ctx, &doc)?;
        let parts = match mark.mixed_share()? {
            None => vec![(mark.any(), (b, v20, v7, v14))],
            Some(share) => {
                let of = |a: Amount| a.part(share, kernel::Rounding::Kopeck);
                let (ab, a20, a7, a14) = (of(b), of(v20), of(v7), of(v14));
                vec![
                    (true, (ab, a20, a7, a14)),
                    (false, (b - ab, v20 - a20, v7 - a7, v14 - a14)),
                ]
            }
        };
        for (assets, (b, v20, v7, v14)) in parts {
            let e = t21
                .entry((ipn.clone(), supplied.year(), supplied.month(), assets))
                .or_default();
            e.0 += b;
            e.1 += v20;
            e.2 += v7;
            e.3 += v14;
        }
    }
    // The credit without a tax invoice (п. 201.11 ПКУ): by the seller's tax number and the month of
    // the ticket, the bill or the receipt (unverified: the form names the tax invoices).
    for c in super::period::over(&months, |p| {
        crate::vat_return::queries::declaration::document_credit::document_credits(ctx, &req.org, p)
    })? {
        let ipn = ipn_of(ctx, c.counterparty)?;
        let e = t21
            .entry((ipn, c.drawn_on.year(), c.drawn_on.month(), false))
            .or_default();
        e.0 += c.base;
        match c.rate.code() {
            "20" => e.1 += c.vat,
            "7" => e.2 += c.vat,
            "14" => e.3 += c.vat,
            _ => {}
        }
    }
    for (n, ((ipn, year, month, assets), (b, v20, v7, v14))) in (1u32..).zip(t21.iter()) {
        f.T21RXXXXG2.set(n, Int::code(ipn.as_str()));
        f.T21RXXXXG31.set(n, *month);
        f.T21RXXXXG32.set(n, *year);
        if *assets {
            f.T21RXXXXG5.set(n, true);
        }
        put_amount(&mut f.T21RXXXXG6, n, *b);
        put_amount(&mut f.T21RXXXXG7, n, *v20);
        put_amount(&mut f.T21RXXXXG8, n, *v7);
        put_amount(&mut f.T21RXXXXG9, n, *v14);
        put_amount(&mut f.T21RXXXXG10, n, *v20 + *v7 + *v14);
    }
    if !t21.is_empty() {
        // The totals are the lines of the return (whole hryvnias): 10.1 + 10.2 + 10.3.
        let line = |c: &Line| {
            lines
                .iter()
                .find(|l| l.code == c.as_str())
                .map(|l| (l.base, l.vat))
                // saturate: a line missing from the return is zero (the form leaves it blank)
                .unwrap_or_default()
        };
        let (b1, v1) = line(&L10_1);
        let (b2, v2) = line(&L10_2);
        let (b3, v3) = line(&L10_3);
        f.R021G6 = uah_cell(b1 + b2 + b3);
        f.R021G7 = uah_cell(v1);
        f.R021G8 = uah_cell(v2);
        f.R021G9 = uah_cell(v3);
        f.R021G10 = uah_cell(v1 + v2 + v3);
        // The line «у тому числі: придбання (будівництво, спорудження, створення) необоротних
        // активів» sums the rows with «+» in графа 5; графа 9 (14 %) holds «х».
        let (b, v20, v7, v14) = assets_total(t21.iter(), |k| k.3);
        f.R0211G6 = uah_cell(round(b));
        f.R0211G7 = uah_cell(round(v20));
        f.R0211G8 = uah_cell(round(v7));
        f.R0211G10 = uah_cell(round(v20 + v7 + v14));
    }
    // Table 2.2 lists registered incoming adjustments of the tax credit by supplier, except those
    // whose decrease line 15 of an earlier period already made, and the decreases of line 15, each
    // with the last day of its month, which is the day its decrease is declared on.
    let returns: Vec<(Date, _)> = super::period::over(&months, |p| {
        Ok(
            crate::vat_return::queries::declaration::line15::return_credit(ctx, &req.org, p)?
                .into_iter()
                .map(|r| (p.last_day(), r))
                .collect(),
        )
    })?;
    let excluded: BTreeMap<Id, (Amount, Amount)> = returns
        .iter()
        .flat_map(|(_, r)| r.excluded.iter().map(|(id, b, v)| (*id, (*b, *v))))
        .collect();
    // Rows of line 14, by supplier: графа 3.1 is the month the corrected tax invoice was drawn up,
    // графа 3.3 the month the adjustment was drawn up (the form of Д1, наказ № 400: «Податкові
    // накладні, які коригуються: період складання» / «Документ, на підставі якого проведено
    // коригування: період складання — розрахунок коригування (рядок 14 декларації)»).
    let mut t22: BTreeMap<AdjustmentRow, Split> = BTreeMap::new();
    for doc in documents_of(ctx, &req.org, span, INCOMING_ADJUSTMENT)? {
        let ipn = ipn_of(ctx, doc.header.get_id("counterparty")?)?;
        let drawn = incoming_invoice::drawn_on(&doc)?;
        // Takes графи 3.1 and 3.2 from the tax invoice that the adjustment corrects.
        let (invoice, assets) = match doc.header.get_id("taxInvoice")? {
            Some(id) => match ctx.document_opt(&id)? {
                Some(ti) => (
                    Some(year_month(incoming_invoice::drawn_on(&ti)?)),
                    incoming_invoice::acquires_assets(ctx, &ti)?,
                ),
                None => (None, false),
            },
            None => (None, false),
        };
        // A decrease goes in with «−»; a change of the nomenclature (код 104) already stores its
        // rows signed.
        let sign = if crate::invoices::documents::incoming_tax_adjustment::row_sign(&doc)? > 0 {
            Decimal::ONE
        } else {
            -Decimal::ONE
        };
        let (mut b, mut v20, mut v7, mut v14) = split(&doc)?;
        if let Some(ex) = excluded.get(&doc.id) {
            let Some(rest) = super::d1_nomenclature::rest_after_line15((b, v20, v7, v14), *ex)
            else {
                continue;
            };
            (b, v20, v7, v14) = rest;
        }
        let e = t22
            .entry((ipn, invoice, assets, year_month(drawn)))
            .or_default();
        e.0 += b.mul_dec(sign);
        e.1 += v20.mul_dec(sign);
        e.2 += v7.mul_dec(sign);
        e.3 += v14.mul_dec(sign);
    }
    // Rows of line 15, with «−»: by supplier, by the tax invoices the decrease corrects (графа 3.1
    // is the period they were drawn up in, графа 3.2 non-current assets; the form makes no
    // exception for line 15, ЗІР 101.24 № 43270; `line15::corrected_invoices`) and by the month of
    // the return (графа 3.4, «інший документ (рядок 15 декларації)»).
    let mut other: BTreeMap<AdjustmentRow, Split> = BTreeMap::new();
    for (last_day, r) in returns.iter().filter(|(_, r)| r.vat.is_positive()) {
        let ipn = ipn_of(ctx, r.key.counterparty)?;
        // saturate: a row without a date is of the last day of the period
        let on = year_month(r.date.unwrap_or(*last_day));
        let parts = crate::vat_return::queries::declaration::line15::corrected_invoices(
            ctx, &req.org, r, *last_day,
        )?;
        // Takes the rate of the decrease from the ratio of its VAT to its base, in whole percent
        // (half away from zero). It is only compared with 20, 7 and 14. A ratio that falls on a
        // half, such as 6,5 %, is no real rate under either way of rounding the half; it is taken
        // as 7 %.
        let percent = r
            .vat
            .mul_dec(Amount::from_int(100).decimal())
            .div_dec(r.base.decimal())
            .map(|p| p.decimal().round_dp_with_strategy(0, kernel::ROUNDING));
        let is = |rate: i64| percent == Some(Amount::from_int(rate).decimal());
        for part in parts {
            let invoice = part.invoice.map(|p| (p.year(), p.month()));
            let e = other
                .entry((ipn.clone(), invoice, part.assets, on))
                .or_default();
            e.0 -= part.base;
            if is(7) {
                e.2 -= part.vat;
            } else if is(14) {
                e.3 -= part.vat;
            } else {
                e.1 -= part.vat;
            }
        }
    }
    super::d1_nomenclature::add(ctx, &returns, &mut other)?;
    // Adjustments of tax invoices of type 14 (services of a nonresident) get no rows by supplier
    // here: the form gives them only the totals «Усього за послугами, отриманими від нерезидента на
    // митній території України: переноситься до рядка 13.1 / 13.2 декларації» (`R0223…`, `R0224…`
    // below).
    let mut n = 0;
    let mut put_row = |f: &mut J0200526, ipn: &str, (b, v20, v7, v14): &Split| -> u32 {
        n += 1;
        f.T22RXXXXG2.set(n, Int::code(ipn));
        put_amount(&mut f.T22RXXXXG4, n, *b);
        put_amount(&mut f.T22RXXXXG5, n, *v20);
        put_amount(&mut f.T22RXXXXG6, n, *v7);
        put_amount(&mut f.T22RXXXXG7, n, *v14);
        put_amount(&mut f.T22RXXXXG8, n, *v20 + *v7 + *v14);
        n
    };
    let put_invoice = |f: &mut J0200526, n: u32, invoice: &Option<(i32, u32)>, assets: bool| {
        if let Some((y, m)) = invoice {
            f.T22RXXXXG311.set(n, *m);
            f.T22RXXXXG312.set(n, *y);
        }
        if assets {
            f.T22RXXXXG32.set(n, true);
        }
    };
    for ((ipn, invoice, assets, (year, month)), split) in &t22 {
        let n = put_row(&mut f, ipn, split);
        put_invoice(&mut f, n, invoice, *assets);
        f.T22RXXXXG331.set(n, *month);
        f.T22RXXXXG332.set(n, *year);
    }
    for ((ipn, invoice, assets, (year, month)), split) in &other {
        let n = put_row(&mut f, ipn, split);
        put_invoice(&mut f, n, invoice, *assets);
        f.T22RXXXXG341.set(n, *month);
        f.T22RXXXXG342.set(n, *year);
    }
    // The totals «Усього за звітний (податковий) період, у тому числі: переноситься до рядка 14
    // декларації» (`R022…`) and «… до рядка 15 декларації» (`R0220…`) are two separate rows of the
    // form, with no total of both. Columns 4 and 8 are the lines of the return (whole hryvnias);
    // columns 5–7 are the sums of the rows by rate.
    let line = |c: &Line| {
        lines
            .iter()
            .find(|l| l.code == c.as_str())
            .map(|l| (l.base, l.vat))
            // saturate: a line missing from the return is zero (the form leaves it blank)
            .unwrap_or_default()
    };
    let totals = |rows: &mut dyn Iterator<Item = &Split>| -> (Amount, Amount, Amount) {
        rows.fold((Amount::ZERO, Amount::ZERO, Amount::ZERO), |a, v| {
            (a.0 + v.1, a.1 + v.2, a.2 + v.3)
        })
    };
    for (cells, any, (base, vat), (v20, v7, v14)) in [
        (
            [
                &mut f.R022G4,
                &mut f.R022G5,
                &mut f.R022G6,
                &mut f.R022G7,
                &mut f.R022G8,
            ],
            !t22.is_empty(),
            line(&L14),
            totals(&mut t22.values()),
        ),
        (
            [
                &mut f.R0220G4,
                &mut f.R0220G5,
                &mut f.R0220G6,
                &mut f.R0220G7,
                &mut f.R0220G8,
            ],
            !other.is_empty(),
            line(&L15),
            totals(&mut other.values()),
        ),
    ] {
        if !any {
            continue;
        }
        let values = [base, round(v20), round(v7), round(v14), vat];
        for (cell, v) in cells.into_iter().zip(values) {
            *cell = uah_cell(v);
        }
    }
    // The line «у тому числі: придбання (будівництво, спорудження, створення) необоротних активів»
    // sums the rows of lines 14 and 15 with «+» in графа 3.2; графа 7 (14 %) holds «х».
    let (b, v20, v7, v14) = assets_total(t22.iter().chain(other.iter()), |k| k.2);
    f.R0221G4 = uah_cell(round(b));
    f.R0221G5 = uah_cell(round(v20));
    f.R0221G6 = uah_cell(round(v7));
    f.R0221G8 = uah_cell(round(v20 + v7 + v14));
    // The totals «Усього за послугами, отриманими від нерезидента на митній території України:
    // переноситься до рядка 13.1 декларації» (`R0223…`: графи 4, 5, 8; 6, 7 are «х») and «… до
    // рядка 13.2» (`R0224…`: графи 4, 6, 8) hold only the adjustments of the tax credit on the tax
    // invoices of type 14 of the period, not the whole line (lines 13.1 and 13.2 of the return bear
    // the code of Д1).
    let [(mut b1, mut v1), (mut b2, mut v2)] = [(Amount::ZERO, Amount::ZERO); 2];
    for p in &months {
        let [(a1, w1), (a2, w2)] = declaration::reverse_charge_adjustments(ctx, &req.org, *p)?;
        (b1, v1, b2, v2) = (b1 + a1, v1 + w1, b2 + a2, v2 + w2);
    }
    f.R0223G4 = uah_cell(round(b1));
    f.R0223G5 = uah_cell(round(v1));
    f.R0223G8 = uah_cell(round(v1));
    f.R0224G4 = uah_cell(round(b2));
    f.R0224G6 = uah_cell(round(v2));
    f.R0224G8 = uah_cell(round(v2));
    Ok(f.into_data(code))
}

/// The exempt supplies of one code of a VAT benefit in a period ([`exempt_supplies_by_code`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExemptSupplies {
    /// Графа 2 of table 2 of Д4.
    pub(crate) name: String,
    /// The volume without VAT (графа 5).
    pub(crate) amount: Amount,
    /// Whether every supply of the code is one that the law takes out of п. 198.5 ПКУ on its date
    /// and under its contract (the list `vat_benefit_exclusions` with its condition of the state
    /// contract); its columns 6–9 then stay empty. A code with both kinds of supplies in the period
    /// shares the purchases like any other (unverified: the form has one row per code).
    pub(crate) no_compensation: bool,
    /// The volume of the supplies of this code that the law takes out of ст. 199 ПКУ.
    pub(crate) no_share: Amount,
}

/// The exempt supplies of `period` by the code of their VAT benefit (table 2 of Д4, columns 2, 3
/// and 5): the exempt rows of the posted tax invoices issued in the period, under the code of the
/// row (else of the contract, else of the item card), with what the list of the exclusions switches
/// off for each on the date of its tax invoice and under its contract.
pub(crate) fn exempt_supplies_by_code(
    ctx: &dyn PostingReads,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<BTreeMap<String, ExemptSupplies>> {
    // Accepts a VAT benefit code of the handbook or the conditional code (type DGCodPilg1406 of the
    // XSD). The tax invoice and the item card admit no other, so the conditional code below
    // replaces only a code of a document saved before that check.
    let vat_code = engine::vat::is_vat_benefit_code;
    let mut by_code: BTreeMap<String, ExemptSupplies> = BTreeMap::new();
    for doc in crate::invoices::registers::erpn::simulator::issued_documents(ctx, org, from, to)? {
        if doc.doc_type != crate::invoices::documents::TAX_INVOICE || !doc.is_posted() {
            continue;
        }
        let contract = doc
            .header
            .read(crate::invoices::documents::tax_invoice::TaxInvoiceHeader::F.contract)?
            .map(|c| c.id());
        let defence = engine::vat::benefits::contract_is_defence_state(ctx, contract.as_ref())?;
        for r in doc.rows(ROWS) {
            if r.text_at(crate::invoices::documents::rows::InvoiceRow::F.vat_rate)? != "EXEMPT" {
                continue;
            }
            // Takes the code of the row, else of the contract, else of the item card.
            let code = crate::invoices::documents::rows::benefit_code_of(ctx, &doc, r)?;
            let name = match &code {
                Some(code) => format!("Операції, звільнені від оподаткування (код пільги {code})"),
                None => "Операції, звільнені від оподаткування".to_string(),
            };
            let code = match code {
                Some(code) if vat_code(&code) => code,
                Some(_) | None => "99999999".to_string(),
            };
            let exclusion = engine::vat::benefits::exclusion(ctx, doc.date, &code, defence)?;
            let amount = r.get_amount("amount")?;
            let e = by_code.entry(code).or_insert_with(|| ExemptSupplies {
                name,
                amount: Amount::ZERO,
                no_compensation: true,
                no_share: Amount::ZERO,
            });
            e.amount += amount;
            e.no_compensation &= exclusion.as_ref().is_some_and(|x| x.no_compensation);
            if exclusion.is_some_and(|x| x.no_share) {
                e.no_share += amount;
            }
        }
    }
    Ok(by_code)
}

/// Maps the codes of table 2 of Д4 to the handbooks of the ДПС on the date of the filing
/// (`filed_on`, the day of the file, as Д1 takes it): Порядок № 21, розд. V-1 п. 2 (ред. наказу
/// № 400) says «У разі відсутності коду пільги у довідниках податкових пільг станом на дату подання
/// декларації у графі 3 … проставляється умовний код «99999999»». A code that the handbook in force
/// on that date does not have joins the row of «99999999» (графа 2 keeps the name with the code of
/// the tax invoice), and the file says so. A code whose benefit has ended according to the handbook
/// stays, because the handbook has it. Without a built-in handbook on the date, the codes stay.
fn on_filing_date(
    ctx: &ReadCtx<'_>,
    by_code: BTreeMap<String, ExemptSupplies>,
    filed_on: Date,
    notices: &mut Vec<engine::notice::Notice>,
) -> Result<BTreeMap<String, ExemptSupplies>> {
    use crate::model::benefit_codes::{HandbookCheck, handbook_check};
    let mut out: BTreeMap<String, ExemptSupplies> = BTreeMap::new();
    for (code, e) in by_code {
        let code = match handbook_check(ctx, filed_on, &code)? {
            HandbookCheck::Missing { handbook } => {
                notices.push(engine::notice::Notice::new(
                    crate::rules::VatNotice::D4BenefitCodeConditional,
                    format!(
                    "Д4, таблиця 2: коду пільги {code} немає в Довідниках податкових пільг ДПС на дату подання {} ({handbook}) — у графі 3 умовний код 99999999 (Порядок № 21, розд. V-1 п. 2). Якщо ДПС уже затвердила новіший довідник з цим кодом, додайте його версією норми «Коди пільг з ПДВ за Довідниками податкових пільг ДПС»",
                    kernel::format_date_ua(filed_on)
                ),
                ));
                engine::vat::VAT_BENEFIT_CONDITIONAL.to_string()
            }
            HandbookCheck::NoHandbook
            | HandbookCheck::Conditional
            | HandbookCheck::Listed
            | HandbookCheck::NotInForce { .. } => code,
        };
        match out.entry(code) {
            std::collections::btree_map::Entry::Vacant(v) => {
                v.insert(e);
            }
            std::collections::btree_map::Entry::Occupied(mut o) => {
                let m = o.get_mut();
                m.amount += e.amount;
                m.no_compensation &= e.no_compensation;
                m.no_share += e.no_share;
            }
        }
    }
    Ok(out)
}

/// Builds Д4 by the form of наказ № 21 у ред. наказу № 400 (ЗІР 101.24 № 42244):
///
/// * table 1, part 1 (`T11…`, total `R011G4`): the supplies that are not an object of VAT (ст. 196
///   ПКУ); part 2 (`T12…`, `R012G4`): the services supplied outside the customs territory and those
///   whose place of supply is abroad under п. 186.2, 186.3 ПКУ; графа 2 is the name of the
///   operation, графа 3 the norm of the Code, графа 4 the volume; `R01G4` goes to line 5;
/// * table 2: the exempt supplies by the code of the benefit (Порядок № 21, розд. V-1 п. 2): графа
///   2 is the name, графа 3 the code (a code that is not a VAT code of the handbook, `1406…`, gets
///   the conditional «99999999», розд. V-1 п. 2 абз. 3; the XSD admits no other), графа 5 the
///   volume (`R02G5` goes to lines 5 and 5.1). Графа 4, the VAT not paid because of the benefit,
///   follows the formula of розд. V-1 п. 3 with the volumes of the purchases used in the exempt
///   supplies of the period (графи 6–9, [`super::d4_purchases::exempt_purchases`]).
fn annex_d4(
    ctx: &ReadCtx<'_>,
    req: &FillRequest,
    span: &VatReturnPeriod,
    code: J0299326Code,
    notices: &mut Vec<engine::notice::Notice>,
) -> Result<FormData> {
    let mut f = J0299326::new();
    let by_code = on_filing_date(
        ctx,
        exempt_supplies_by_code(ctx, &req.org, span.from(), span.to())?,
        req.today,
        notices,
    )?;
    let mut n2 = 0u32;
    // A benefit that the law takes out of п. 198.5 ПКУ (the list `vat_benefit_exclusions` on the
    // date of each supply and under its contract) used no purchase with liabilities under п. 198.5
    // / 199.1, so columns 6–9 belong to the other benefits (Порядок № 21 розд. V-1 п. 3 counts the
    // purchases «на такі операції платником податку нараховано податкові зобов'язання відповідно до
    // пункту 198.5 статті 198 та пункту 199.1 статті 199»). Its column 4 is its whole volume × 20
    // %.
    let mut excluded: BTreeSet<String> = BTreeSet::new();
    for (code, e) in &by_code {
        if e.no_compensation {
            excluded.insert(code.clone());
        }
    }
    // If every benefit is excluded, the purchases stay split over all of them.
    if excluded.len() == by_code.len() {
        excluded.clear();
    }
    // The графа 5 of every benefit goes into `R02G5` (lines 5 and 5.1), but only the benefits that
    // share the purchases form the basis of their split (which is therefore not what goes into
    // `R02G5`).
    let all2: Amount = by_code.values().map(|e| e.amount).sum();
    let mut total2 = Amount::ZERO;
    for (code, e) in &by_code {
        if !excluded.contains(code) {
            total2 += e.amount;
        }
    }
    // The purchases used in the exempt supplies (columns 6–9) and the VAT not paid because of the
    // benefit (column 4), split by the benefits in proportion to their volume.
    let used = super::d4_purchases::exempt_purchases(ctx, &req.org, span)?;
    // The formula of розд. V-1 п. 3 Порядку № 21 multiplies every volume by 20 %, regardless of the
    // purchase rate: 20 % is the basic rate of the period (пп. «а» п. 193.1 ПКУ, taken from the
    // history of the rates).
    let benefit_rate = engine::vat::VatRates::on(ctx, span.to())?.standard_percent()?;
    let mut left = used;
    let mut totals = [Amount::ZERO; 5];
    let rows = by_code.len() - excluded.len();
    let mut shared = 0usize;
    for (code, e) in &by_code {
        let (name, base) = (&e.name, &e.amount);
        n2 += 1;
        f.T2RXXXXG2S.set(n2, name.as_str());
        f.T2RXXXXG3.set(n2, Int::code(code.as_str()));
        f.T2RXXXXG5.set(n2, *base);
        // The last benefit takes the rest, so the columns add up to the purchases of the period.
        let part = if excluded.contains(code) {
            super::d4_purchases::ExemptPurchases::default()
        } else {
            shared += 1;
            if shared == rows {
                left
            } else {
                used.share(*base, total2)
            }
        };
        left = left.minus(part);
        for (column, amount) in [
            (&mut f.T2RXXXXG6, part.rate20),
            (&mut f.T2RXXXXG7, part.rate7),
            (&mut f.T2RXXXXG8, part.exempt_or_zero),
            (&mut f.T2RXXXXG9, part.rate14),
        ] {
            if !amount.is_zero() {
                column.set(n2, amount);
            }
        }
        // By розд. V-1 п. 3 Порядку № 21, ΣПП = V пост. зв. × 20 % − (V прид. 20 % + V прид. 7 % +
        // V прид. 0 %/зв. + V прид. 14 %) × 20 %. A negative sum is not filled in (виноска **
        // бланка).
        let not_paid = (*base - part.sum()).percent(benefit_rate, kernel::Rounding::Kopeck);
        if not_paid.is_positive() {
            f.T2RXXXXG4.set(n2, not_paid);
            totals[0] += not_paid;
        }
        totals[1] += part.rate20;
        totals[2] += part.rate7;
        totals[3] += part.exempt_or_zero;
        totals[4] += part.rate14;
    }
    f.R02G4 = rounded_cell(totals[0]);
    f.R02G6 = rounded_cell(totals[1]);
    f.R02G7 = rounded_cell(totals[2]);
    f.R02G8 = rounded_cell(totals[3]);
    f.R02G9 = rounded_cell(totals[4]);
    // Table 1: part 1 holds supplies that are not an object of VAT (ст. 196 ПКУ), part 2 services
    // abroad (пп. «б» п. 185.1, п. 186.2–186.3 ПКУ). Rows are grouped by the name of the operation
    // and the norm.
    let mut not_object: BTreeMap<(bool, String, String), Amount> = BTreeMap::new();
    for op in super::period::over(&declaration::months_of(span), |p| {
        declaration::not_object_operations(ctx, &req.org, p)
    })? {
        let base = op.amount;
        let Some(doc) = ctx.document_opt(&op.recorder)? else {
            continue;
        };
        // An event that names its norm (пп. 196.1.5 for the assignment of a claim) goes into part 1
        // regardless of the contract of its document. Goods (a non-current asset) supplied where
        // they lie outside the customs territory are outside the object of VAT under пп. «а»
        // п. 185.1 and пп. «а» п. 186.1 ПКУ, so they go into part 1 of table 1 with that norm, not
        // «ст. 196» (графа 3 is «норма ПКУ (підпункт, пункт та стаття ПКУ)», ЗІР 101.24 № 42244).
        // Services abroad go into part 2. Otherwise the general norm of the part applies.
        let goods = op.norm.is_none()
            && crate::invoices::queries::not_object::goods_supplied_abroad(ctx, &doc)?;
        let abroad = op.norm.is_none()
            && !goods
            && crate::invoices::queries::not_object::supplied_abroad(ctx, &doc)?;
        let norm = match op.norm {
            Some(n) => n,
            None if goods => crate::invoices::queries::not_object::GOODS_ABROAD_NORM.to_string(),
            None if abroad => "пп. «б» п. 185.1, п. 186.3 ПКУ".to_string(),
            None => "ст. 196 ПКУ".to_string(),
        };
        let mut names: Vec<String> = op.operation.into_iter().collect();
        // Puts «назва операції» into графа 2 (ЗІР 101.24 № 42244): for goods abroad the operation
        // itself, for services the names of the services.
        if goods {
            names.push(crate::invoices::queries::not_object::GOODS_ABROAD_OPERATION.to_string());
        }
        for (table, row) in doc
            .tables
            .iter()
            .flat_map(|(t, rows)| rows.iter().map(move |r| (t, r)))
        {
            if goods || !crate::invoices::queries::not_object::is_not_object_row(row)? {
                continue;
            }
            let name = match row.get_id("item")? {
                Some(i) => ctx
                    .catalog_item_opt(&i)?
                    .map(|c| c.name)
                    // saturate: an item not found is named blank
                    .unwrap_or_default(),
                // This is a row of another module's document, named by the label of its form.
                None => row.text_of(
                    "description",
                    &ctx.app()
                        .doc_field_label(&doc.doc_type, Some(table), "description"),
                )?,
            };
            let name = name.trim().to_string();
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
        let name = if names.is_empty() {
            "Операції, що не є об'єктом оподаткування".to_string()
        } else {
            names.join(", ")
        };
        *not_object.entry((abroad, norm, name)).or_default() += base;
    }
    let (mut n11, mut n12) = (0u32, 0u32);
    let (mut total11, mut total12) = (Amount::ZERO, Amount::ZERO);
    for ((abroad, norm, name), base) in &not_object {
        // Part 2 (abroad) or part 1: the name, the norm and the volume.
        let (names, norms, bases, n, total) = if *abroad {
            (
                &mut f.T12RXXXXG2S,
                &mut f.T12RXXXXG3S,
                &mut f.T12RXXXXG4,
                &mut n12,
                &mut total12,
            )
        } else {
            (
                &mut f.T11RXXXXG2S,
                &mut f.T11RXXXXG3S,
                &mut f.T11RXXXXG4,
                &mut n11,
                &mut total11,
            )
        };
        *n += 1;
        names.set(*n, name.as_str());
        norms.set(*n, norm.as_str());
        bases.set(*n, *base);
        *total += *base;
    }
    f.R011G4 = (!total11.is_zero()).then(|| Dec2::from(total11));
    f.R012G4 = (!total12.is_zero()).then(|| Dec2::from(total12));
    f.R01G4 = rounded_cell(total11 + total12);
    f.R02G5 = rounded_cell(all2);
    Ok(f.into_data(code))
}

/// Builds Д5. Table 1 holds the share of the taxable supplies for the current year (row 1, the
/// December return) and for the first period with untaxed supplies (row 2, п. 199.3 ПКУ). Table 2
/// holds the adjustments of the annual recalculation (п. 199.4 ПКУ) by consolidated tax invoice:
/// volumes (columns 6–8) and VAT (columns 9–11) at 20 / 7 / 14 % with the sign, and totals in whole
/// hryvnias (`crate::vat_return::share_recalc`).
pub fn annex_d5(d5: &crate::vat_return::share_recalc::D5, code: J0215726Code) -> Result<FormData> {
    let mut f = J0215726::new();
    // The share and the rest to 100 %, two decimals (column 6 of table 1, `VatCreditCoef`).
    let percent = |share: kernel::VatCreditCoef, rest: bool| {
        let v = if rest {
            kernel::VatCreditCoef::HUNDRED.value() - share.value()
        } else {
            share.value()
        };
        Dec2::exact(v).ok_or_else(|| {
            Error::internal(format!(
                "Частка оподатковуваних операцій {v} має більше двох знаків після коми"
            ))
        })
    };
    for (figures, [g4, g5], [g6, g7]) in [
        (
            d5.current_year,
            [&mut f.R011G4, &mut f.R011G5],
            [&mut f.R011G6, &mut f.R011G7],
        ),
        (
            d5.first_period,
            [&mut f.R012G4, &mut f.R012G5],
            [&mut f.R012G6, &mut f.R012G7],
        ),
    ] {
        let Some((total, taxable, share)) = figures else {
            continue;
        };
        *g4 = Some(uah(round(total)));
        *g5 = Some(uah(round(taxable)));
        *g6 = Some(percent(share, false)?);
        *g7 = Some(percent(share, true)?);
    }
    let mut totals = [Amount::ZERO; 6];
    for (n, r) in (1u32..).zip(d5.recalc.iter()) {
        f.T2RXXXXG2D.set(n, r.invoice.date);
        f.T2RXXXXG3S.set(
            n,
            numbering::serial_of(&r.invoice)
                .map(|s| s.to_string())
                .unwrap_or_else(|| r.invoice.number.clone()),
        );
        f.T2RXXXXG4D.set(n, r.adjustment.date);
        f.T2RXXXXG5S.set(
            n,
            numbering::serial_of(&r.adjustment)
                .map(|s| s.to_string())
                .unwrap_or_else(|| r.adjustment.number.clone()),
        );
        for (rate, base, vat) in &r.by_rate {
            // Volumes (columns 6–8) and VAT (columns 9–11) at 20 / 7 / 14 %.
            let (col, bases, vats) = match rate.as_str() {
                "20" => (0, &mut f.T2RXXXXG6, &mut f.T2RXXXXG9),
                "7" => (1, &mut f.T2RXXXXG7, &mut f.T2RXXXXG10),
                "14" => (2, &mut f.T2RXXXXG8, &mut f.T2RXXXXG11),
                _ => continue,
            };
            put_amount(bases, n, *base);
            put_amount(vats, n, *vat);
            totals[col] += *base;
            totals[3 + col] += *vat;
        }
    }
    for (cell, v) in [
        &mut f.R02G6,
        &mut f.R02G7,
        &mut f.R02G8,
        &mut f.R02G9,
        &mut f.R02G10,
        &mut f.R02G11,
    ]
    .into_iter()
    .zip(totals)
    {
        *cell = rounded_cell(v);
    }
    Ok(f.into_data(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_matches_the_schema() {
        assert_eq!(package().problems(), Vec::<String>::new());
        assert_eq!(package_of(&F).problems(), Vec::<String>::new());
    }

    #[test]
    fn whole_hryvnias_round_half_away_from_zero() {
        // Порядок № 21, розд. III п. 4, «за загальними правилами округлення»: 28 166,50 → 28 167;
        // −48,50 → −49.
        assert_eq!(
            uah(Amount::from_scaled(2_816_650)).decimal(),
            rust_decimal_macros::dec!(28167)
        );
        assert_eq!(
            uah(Amount::from_scaled(-4_850)).decimal(),
            rust_decimal_macros::dec!(-49)
        );
        assert_eq!(
            uah(Amount::from_scaled(2_816_649)).decimal(),
            rust_decimal_macros::dec!(28166)
        );
    }
}
