//! Print forms of the statements: the official header of the forms (НП(С)БО 1 додаток 1, НП(С)БО 25
//! додатки 1, 2) with the codes block, the title with the number of the form and the code by ДКУД,
//! the lines in the presented units of the form (thousands of hryvnias) with brackets for the
//! expenses and losses, the signatures «Власне ім'я ПРІЗВИЩЕ» and the footer with the mapping
//! version and the ledger fingerprint; they are marked «чернетка» until the statements of the
//! period are approved.
//!
//! * the balance sheet and the income statement: [`crate::forms::Balance1m`]
//!   (`statements.balance_1m`) and [`crate::forms::Income2m`] (`statements.income_2m`), every
//!   edition of their forms;
//! * [`CashFlowPrint`] (`statements.fs_cash_flow`): forms 3 and 3-н;
//! * [`EquityPrint`] (`statements.fs_equity`): form 4 (landscape);
//! * [`NotesPrint`] (`statements.fs_notes`): the sections of form 5 (landscape).

use chrono::{Datelike, NaiveDate};
use engine::core_catalogs::{OrganizationData, OrganizationDataDraft};
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;
use print::data::{self, Align, Col, Frame, Table};
use print::format;
use serde::Serialize;

use crate::model::edition::{FormKind, Framework, LineKind};
use crate::queries::package;
use crate::queries::run::{FormRun, tax_period_of};
use crate::queries::store;
use crate::queries::view::{self, presented_text, view_lines};

/// Shared blocks of the statement forms (`#import "/statements.typ": *`).
pub const STATEMENTS_TYP: &str = include_str!("../../templates/statements.typ");
pub const STATEMENTS_TYP_PATH: &str = "/statements.typ";
/// Template of a line form (balance sheet, income statement, cash flow).
pub const LINES_TEMPLATE: &str = include_str!("../../templates/fs_lines.typ");
/// Template of a table form (form 4, form 5).
pub const TABLES_TEMPLATE: &str = include_str!("../../templates/fs_tables.typ");

/// The reporting period in the title of a form: «за I квартал 2026 р.», «за I півріччя 2026 р.»,
/// «за 9 місяців 2026 р.», «за 2026 рік», a month «за березень 2026 р.», months from January
/// «за січень – травень 2026 р.», any other range «за період з 05.01.2026 по 20.01.2026».
pub fn statement_period_label(from: NaiveDate, to: NaiveDate) -> String {
    let month_end = to.succ_opt().is_some_and(|next| next.month() != to.month());
    let same_year = from.year() == to.year();
    if month_end && from.day() == 1 && same_year {
        let year = to.year();
        if from.month() == 1 {
            match to.month() {
                3 => return format!("за I квартал {year} р."),
                6 => return format!("за I півріччя {year} р."),
                9 => return format!("за 9 місяців {year} р."),
                12 => return format!("за {year} рік"),
                1 => return format!("за {} {year} р.", format::month_name(1)),
                m => {
                    return format!(
                        "за {} – {} {year} р.",
                        format::month_name(1),
                        format::month_name(m)
                    );
                }
            }
        }
        if from.month() == to.month() {
            return format!("за {} {year} р.", format::month_name(to.month()));
        }
        return format!(
            "за {} – {} {year} р.",
            format::month_name(from.month()),
            format::month_name(to.month())
        );
    }
    format!("за період з {} по {}", format::date(from), format::date(to))
}

fn set_title(f: Framework) -> &'static str {
    match f {
        Framework::Micro => "Фінансова звітність мікропідприємства",
        Framework::Small => "Фінансова звітність малого підприємства",
        Framework::Full => "",
    }
}

/// The settlement of an address («03150, м. Київ, вул. …» → «м. Київ»).
fn settlement_of(address: &str) -> String {
    address
        .split(',')
        .map(str::trim)
        .find(|part| {
            ["м. ", "смт ", "с. ", "селище ", "село "]
                .iter()
                .any(|p| part.starts_with(p))
        })
        // saturate: an address without a settlement leaves the territory blank, to fill in by hand
        .unwrap_or_default()
        .to_string()
}

/// A detail of the organization card as the form prints it: a blank one leaves an empty cell of the
/// form, to fill in by hand.
fn shown(value: Option<String>) -> String {
    // saturate: a blank detail of the card is an empty cell of the printed form
    value.unwrap_or_default()
}

/// Code of the organizational and legal form (КОПФГ, ДК 002:2004) by the full name when the
/// organization card has none: only the forms that are unambiguous by their name.
fn legal_form_by_name(full_name: &str) -> Option<(&'static str, &'static str)> {
    const FORMS: &[(&str, &str, &str)] = &[
        (
            "товариство з обмеженою відповідальністю",
            "240",
            "Товариство з обмеженою відповідальністю",
        ),
        ("тов ", "240", "Товариство з обмеженою відповідальністю"),
    ];
    let name = full_name.trim().to_lowercase() + " ";
    FORMS
        .iter()
        .find(|(prefix, _, _)| name.starts_with(prefix))
        .map(|(_, code, label)| (*code, *label))
}

/// The details of the enterprise in the header of the simplified statements (НП(С)БО 25, додатки 1
/// і 2), as the closing forms fill them: КОПФГ and the organizational and legal form come from the
/// full name when the card has none, and the settlement from the address. They fill in the details
/// missing from the header of a form ([`merge_header`]).
#[derive(Serialize, Debug, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Requisites {
    pub enterprise: String,
    pub edrpou: String,
    pub territory: String,
    pub katottg: String,
    pub legal_form: String,
    pub kopfg: String,
    pub activity: String,
    pub kved: String,
    pub address: String,
}

/// The data of the organization card (every field may be blank; a malformed one gives the error of
/// its field).
fn card_of(item: &engine::catalog::CatalogItem) -> Result<OrganizationDataDraft> {
    item.data_draft::<OrganizationData>().strict()
}

/// The address with the phone: «03150, м. Київ, …, тел. …».
fn address_with_phone(address: &str, phone: &str) -> String {
    match (address.is_empty(), phone.is_empty()) {
        (false, false) => format!("{address}, тел. {phone}"),
        (false, true) => address.to_string(),
        (true, false) => format!("тел. {phone}"),
        (true, true) => String::new(),
    }
}

/// The details of the enterprise for the simplified statements ([`Requisites`]).
///
/// The organization card keeps ЄДРПОУ, the name and the address; the other codes are read from its
/// optional fields `katottg`, `territory`, `kopfg`, `legalForm`, `kved`, `kvedName` and `phone`,
/// and are left blank (to fill in by hand) without them.
pub fn statement_header(
    ctx: &PrintCtx<'_>,
    org: &Id,
    reporting_date: NaiveDate,
) -> Result<Requisites> {
    let item = ctx.catalog_item_of(Organization::CODE, org)?;
    let party = ctx.organization(org, reporting_date)?;
    let card = card_of(&item)?;
    let (mut kopfg, mut legal_form) = (shown(card.kopfg), shown(card.legal_form));
    if kopfg.is_empty()
        && let Some((code, label)) = legal_form_by_name(&party.full_name)
    {
        kopfg = code.to_string();
        if legal_form.is_empty() {
            legal_form = label.to_string();
        }
    }
    let mut territory = shown(card.territory);
    if territory.is_empty() {
        territory = settlement_of(&party.address);
    }
    let phone = shown(card.phone);
    Ok(Requisites {
        enterprise: party.full_name.clone(),
        edrpou: party.code.clone(),
        territory,
        katottg: shown(card.katottg.map(|k| k.to_string())),
        legal_form,
        kopfg,
        activity: shown(card.kved_name),
        kved: shown(card.kved),
        address: address_with_phone(&party.address, &phone),
    })
}

/// The header of a form (`header` of the templates `fs_lines.typ`, `fs_tables.typ`).
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HeaderData {
    pub appendix: Vec<String>,
    /// The codes block: year, month, day.
    pub date: [String; 3],
    pub enterprise: String,
    pub edrpou: String,
    pub territory: String,
    pub katottg: String,
    pub legal_form: String,
    pub kopfg: String,
    pub legal_form_label: &'static str,
    pub legal_form_code_label: &'static str,
    pub activity: String,
    pub kved: String,
    /// The codes that the header shows (the keys of the template stay flat).
    #[serde(flatten)]
    pub codes: HeaderCodes,
    pub nace: String,
    pub employees: String,
    pub address_label: &'static str,
    pub address: String,
    pub unit: String,
    pub standards: bool,
    pub full: bool,
}

/// The codes a header of a form shows: the code NACE (from 01.01.2027, наказ № 483), the codes of
/// the territory, the legal form and the activity.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HeaderCodes {
    pub show_nace: bool,
    pub show_codes: bool,
}

/// A signature under a form: «Керівник ____ (підпис) ____ (Власне ім'я ПРІЗВИЩЕ)».
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct SignatureData {
    pub role: &'static str,
    pub name: engine::kernel::SignatoryName,
}

/// The header of a form: the reference to the approved form; the codes block (its date is the day
/// after the reporting date: «2027 | 01 | 01» for the year 2026); the enterprise and its codes by
/// ЄДРПОУ, КАТОТТГ, КОПФГ and КВЕД; the average number of employees, the address and phone, the
/// unit of measure and the flags «складено за П(С)БО / за МСФЗ» (form 1).
pub fn header(ctx: &PrintCtx<'_>, run: &FormRun) -> Result<HeaderData> {
    let ed = run.edition;
    let item = ctx.catalog_item_of(Organization::CODE, &run.org)?;
    let party = ctx.organization(&run.org, run.period.to)?;
    let card = card_of(&item)?;
    let box_date = run.period.to.succ_opt().ok_or_else(|| {
        Error::internal(format!("немає дня після звітної дати {}", run.period.to))
    })?;
    let mut territory = shown(card.territory.clone());
    if territory.is_empty() {
        territory = settlement_of(&party.address);
    }
    let phone = shown(card.phone.clone());
    let employees = shown(card.employees.map(|n| n.to_string()));
    // From 01.01.2027 the header of every form changes (Зміни, затв. наказом Мінфіну від 15.09.2026
    // № 483, п. 1 пп. 4: НП(С)БО 25 додатки 1, 2; п. 2: форма № 5; п. 5: НП(С)БО 1 додатки 1, 2;
    // чинні з 01.01.2027 за наказом № 520 п. 3): «господарювання» виключено, «за КОПФГ» → «за
    // Словником ОПФ», «Вид економічної діяльності … за КВЕД … за NACE 2.1-UA», «Адреса» →
    // «Місцезнаходження».
    let order_483 = edition_2027_header(run.period.to);
    let address_label = if order_483 {
        "Місцезнаходження, телефон"
    } else {
        "Адреса, телефон"
    };
    let nace = if order_483 {
        // saturate: without a КВЕД on the card there is no NACE code either (an empty cell)
        nace_of(ctx, card.kved.as_deref().unwrap_or_default())?
    } else {
        String::new()
    };
    Ok(HeaderData {
        appendix: ed.appendix.clone(),
        date: [
            box_date.format("%Y").to_string(),
            box_date.format("%m").to_string(),
            box_date.format("%d").to_string(),
        ],
        enterprise: party.full_name.clone(),
        edrpou: party.code.clone(),
        territory,
        katottg: shown(card.katottg.map(|k| k.to_string())),
        legal_form: shown(card.legal_form),
        kopfg: shown(card.kopfg),
        legal_form_label: if order_483 {
            "Організаційно-правова форма"
        } else {
            "Організаційно-правова форма господарювання"
        },
        legal_form_code_label: if order_483 {
            "за Словником ОПФ"
        } else {
            "за КОПФГ"
        },
        activity: shown(card.kved_name),
        kved: shown(card.kved),
        codes: HeaderCodes {
            show_nace: order_483,
            show_codes: matches!(ed.kind, FormKind::Balance) || ed.framework != Framework::Full,
        },
        nace,
        employees: if ed.kind == FormKind::Balance {
            employees
        } else {
            String::new()
        },
        address_label,
        address: address_with_phone(&party.address, &phone),
        unit: ed.unit.clone(),
        standards: ed.form == "1",
        full: ed.framework == Framework::Full,
    })
}

/// Whether a form takes the header and the signatures as changed by order № 483: true for a period
/// ending on or after 01.01.2027, when the Changes are in force (наказ № 520 п. 3).
fn edition_2027_header(to: NaiveDate) -> bool {
    // not-a-norm: form: the first periods of the statement form edition introduced by наказ № 483
    // (periods ending from 01.01.2027), part of the form edition (decision N4)
    to.year() >= 2027
}

/// The NACE 2.1-UA code of the main activity (footnote 3 of the forms in the edition of order
/// № 483: «Заповнюється код основного виду економічної діяльності за КВЕД-2010 та/або NACE
/// 2.1-UA»). It is the class from the table of Держстат when the class of КВЕД maps to one class
/// only, and blank otherwise, to fill in by hand. The organization card has no field for the code
/// (the `nace` key, which it never had, is not read).
fn nace_of(ctx: &PrintCtx<'_>, kved: &str) -> Result<String> {
    Ok(
        match crate::queries::survey::nace::targets(ctx, kved)?.as_slice() {
            [t] if t.is_unique() => t.code.clone(),
            _ => String::new(),
        },
    )
}

/// «Керівник ____ (підпис) ____ (Власне ім'я ПРІЗВИЩЕ)», «Головний бухгалтер …».
pub fn signatures(ctx: &PrintCtx<'_>, run: &FormRun) -> Result<Vec<SignatureData>> {
    let party = ctx.organization(&run.org, run.period.to)?;
    // наказ № 483 (з 01.01.2027): «Головний бухгалтер (особа, яка забезпечує ведення
    // бухгалтерського обліку підприємства)»
    let accountant_role = if edition_2027_header(run.period.to) {
        "Головний бухгалтер (особа, яка забезпечує ведення бухгалтерського обліку підприємства)"
    } else {
        "Головний бухгалтер"
    };
    Ok(vec![
        SignatureData {
            role: "Керівник",
            name: party.director_name.clone(),
        },
        SignatureData {
            role: accountant_role,
            name: party.accountant_name.clone(),
        },
    ])
}

/// The title of a form: «Баланс (Звіт про фінансовий стан) на 31 грудня 2026 р.».
pub fn title_period(run: &FormRun) -> String {
    match run.edition.kind {
        FormKind::Balance => format!("на {}", format::date_long(run.period.to)),
        FormKind::Income
        | FormKind::CashFlow
        | FormKind::CashFlowIndirect
        | FormKind::Equity
        | FormKind::Notes => statement_period_label(run.period.from, run.period.to),
    }
}

/// The footer: system, mapping, ledger fingerprint; «чернетка» until approved.
pub fn footer(ctx: &PrintCtx<'_>, run: &FormRun) -> Result<(String, bool)> {
    let fingerprint = package::fingerprint(ctx, &run.org, run.period)?;
    let to = run.period.to;
    let approved = match store::current_run(ctx, &run.org, tax_period_of(to))? {
        Some(snap) => package::effective_status(ctx, &run.org, &snap)?.in_force(),
        None => false,
    };
    let short: String = fingerprint.chars().take(12).collect();
    Ok((
        format!(
            "Сформовано: chekchek, редакція форми {}, контрольна сума {short}{}",
            run.edition.id(),
            if approved { "" } else { ", чернетка" }
        ),
        approved,
    ))
}

/// The lines of a line form in presented values: «Стаття | Код рядка | гр. 3 | гр. 4». The balance
/// sheet has a table of the assets «Актив | …» and a table of the equity and liabilities «Пасив |
/// …», as on the official form; form 3-н has «надходження» and «видаток» for every period.
pub fn line_tables(run: &FormRun) -> Vec<Table> {
    let ed = run.edition;
    let indirect = ed.kind == FormKind::CashFlowIndirect;
    let new_table = |first: &str| {
        let mut cols = vec![
            Col::text(first, 1),
            Col::fixed("Код рядка", 14, Align::Center),
        ];
        for c in &run.columns {
            if indirect {
                cols.push(Col::fixed(
                    &format!("{}: надходження", c.label),
                    24,
                    Align::Right,
                ));
                cols.push(Col::fixed(
                    &format!("{}: видаток", c.label),
                    24,
                    Align::Right,
                ));
            } else {
                cols.push(Col::fixed(c.label, 31, Align::Right));
            }
        }
        Table::new(cols).numbers()
    };
    let mut tables: Vec<Table> = Vec::new();
    let mut current: Option<Table> = None;
    for v in view_lines(run) {
        let l = v.def;
        if l.kind == LineKind::Header {
            // «АКТИВ» / «ПАСИВ» of the balance sheet start a table of the side
            if l.label.chars().all(|c| !c.is_lowercase()) && ed.kind == FormKind::Balance {
                if let Some(t) = current.take() {
                    tables.push(t);
                }
                let side = if l.section == "assets" {
                    "Актив"
                } else {
                    "Пасив"
                };
                current = Some(new_table(side));
                continue;
            }
            current
                .get_or_insert_with(|| new_table("Стаття"))
                .level_row(0, true, vec![l.label.clone()]);
            continue;
        }
        let t = current.get_or_insert_with(|| new_table("Стаття"));
        let bold = matches!(l.kind, LineKind::Formula | LineKind::Result)
            || l.label.split_once(". ").is_some_and(|(n, _)| {
                !n.is_empty() && n.chars().all(|c| matches!(c, 'I' | 'V' | 'X'))
            });
        let mut cells = vec![v.label.clone(), v.code.clone()];
        for c in &run.columns {
            if l.section == "eps" {
                let x = run.eps.get(c.key).map(|e| {
                    view::number_text(
                        e.value_of(&v.code),
                        crate::domain::eps::EarningsPerShare::decimals_of(&v.code),
                    )
                });
                // saturate: a column without earnings per share keeps its cell empty
                cells.push(x.unwrap_or_default());
                continue;
            }
            let u = v.units(run, c.key);
            if indirect {
                let (inflow, outflow) = if l.bracket {
                    (0, u)
                } else if u >= 0 {
                    (u, 0)
                } else {
                    (0, -u)
                };
                cells.push(presented_text(inflow, ed.step, false));
                cells.push(presented_text(outflow, ed.step, outflow != 0));
            } else {
                // An expense line that may turn into income (2300 «Витрати (дохід) з податку на
                // прибуток») shows the income as a positive number without brackets.
                let shown = if v.def.bracket && v.def.any_sign && !v.loss && u < 0 {
                    -u
                } else {
                    u
                };
                cells.push(presented_text(shown, ed.step, v.in_brackets(u)));
            }
        }
        t.level_row(u32::from(l.level), bold, cells);
    }
    if let Some(t) = current {
        tables.push(t);
    }
    for t in &mut tables {
        t.fit_width(data::PORTRAIT_WIDTH_MM);
    }
    tables
}

/// A table of a table form in presented values.
pub fn table_of(run: &FormRun, code: &str, landscape: bool) -> Option<(String, Table)> {
    let ed = run.edition;
    let def = ed.table(code)?;
    let t = run.table(code)?;
    let mut cols = vec![
        Col::text("Стаття", 1),
        Col::fixed("Код рядка", 12, Align::Center),
    ];
    for c in &def.columns {
        cols.push(Col::number(&c.label));
    }
    let mut table = Table::new(cols).numbers().size(65);
    for r in &def.rows {
        if !r.has_value() {
            table.level_row(0, true, vec![r.label.clone()]);
            continue;
        }
        let mut cells = vec![r.label.clone(), r.code.clone()];
        for c in &def.columns {
            let u = t.units(&r.code, &c.key);
            let brackets = (c.bracket && u > 0) || u < 0;
            cells.push(presented_text(u, ed.step, brackets));
        }
        table.level_row(u32::from(r.level), r.kind == LineKind::Formula, cells);
    }
    table.fit_width(if landscape {
        data::LANDSCAPE_WIDTH_MM
    } else {
        data::PORTRAIT_WIDTH_MM
    });
    Some((def.title.clone(), table))
}

/// Notes under a form: the mapping remarks of an unverified edition, the sources of the
/// comparative columns, the diagnostics of error severity.
fn notes(run: &FormRun) -> Vec<String> {
    let mut out = Vec::new();
    for c in &run.columns {
        if c.source != crate::queries::run::ColumnSource::Ledger {
            out.push(format!(
                "Графа «{}»: {}.",
                c.label,
                package::source_label(c.source)
            ));
        }
    }
    for d in run.errors() {
        out.push(format!("Увага: {}", d.message));
    }
    if !run.edition.verified {
        out.push(format!(
            "Редакцію форми {} не звірено з офіційним бланком: перевірте коди рядків перед поданням.",
            run.edition.id()
        ));
    }
    out
}

/// Fills the empty details of `header` from `base` (the header of the simplified statements in the
/// closing forms: КОПФГ by the full name of the organization, the settlement).
pub fn merge_header(header: &mut HeaderData, base: &Requisites) {
    let fill = |into: &mut String, from: &String| {
        if into.is_empty() {
            into.clone_from(from);
        }
    };
    fill(&mut header.enterprise, &base.enterprise);
    fill(&mut header.edrpou, &base.edrpou);
    fill(&mut header.territory, &base.territory);
    fill(&mut header.katottg, &base.katottg);
    fill(&mut header.legal_form, &base.legal_form);
    fill(&mut header.kopfg, &base.kopfg);
    fill(&mut header.activity, &base.activity);
    fill(&mut header.kved, &base.kved);
    fill(&mut header.address, &base.address);
}

/// The data of a form of the statements (the templates `fs_lines.typ`, `fs_tables.typ`).
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FormData<T: Serialize> {
    pub frame: Frame,
    pub header: HeaderData,
    pub set: &'static str,
    pub title: String,
    pub period: String,
    pub form_code: String,
    pub dkud: String,
    pub tables: Vec<T>,
    pub notes: Vec<String>,
    pub signatures: Vec<SignatureData>,
}

/// A table of a table form with its title (blank when the form has one table).
#[derive(Serialize, Debug, Clone)]
pub struct TitledTable {
    pub title: String,
    pub table: Table,
}

/// The frame of a form: the title, the organization and the period, the footer.
fn frame_of(ctx: &PrintCtx<'_>, run: &FormRun, landscape: bool) -> Result<Frame> {
    let ed = run.edition;
    let party = ctx.organization(&run.org, run.period.to)?;
    let (footer, _) = footer(ctx, run)?;
    let mut frame = Frame::report(
        &format!("{} (форма № {})", ed.title, ed.form),
        &format!("{} {}", party.name, title_period(run)),
        landscape,
    );
    frame.footer = footer;
    Ok(frame)
}

/// The data of a form with its tables.
fn form_data<T: Serialize>(
    ctx: &PrintCtx<'_>,
    run: &FormRun,
    frame: Frame,
    header: HeaderData,
    tables: Vec<T>,
) -> Result<FormData<T>> {
    let ed = run.edition;
    Ok(FormData {
        frame,
        header,
        set: set_title(ed.framework),
        title: ed.print_title.clone(),
        period: title_period(run),
        form_code: ed.form.clone(),
        dkud: ed.dkud.clone(),
        tables,
        notes: notes(run),
        signatures: signatures(ctx, run)?,
    })
}

/// The data of a line form (the template `fs_lines.typ`); `header_base` fills in the details
/// missing from the organization card.
pub fn line_form_data(
    ctx: &PrintCtx<'_>,
    run: &FormRun,
    header_base: Option<&Requisites>,
) -> Result<FormData<Table>> {
    let frame = frame_of(ctx, run, false)?;
    let mut head = header(ctx, run)?;
    if let Some(base) = header_base {
        merge_header(&mut head, base);
    }
    form_data(ctx, run, frame, head, line_tables(run))
}

/// Data of a table form (the template `fs_tables.typ`).
pub fn table_form_data(
    ctx: &PrintCtx<'_>,
    run: &FormRun,
    only: Option<&str>,
) -> Result<FormData<TitledTable>> {
    let ed = run.edition;
    let frame = frame_of(ctx, run, true)?;
    let tables: Vec<TitledTable> = ed
        .tables
        .iter()
        .filter(|t| only.is_none_or(|o| o == t.code))
        .filter_map(|t| table_of(run, &t.code, true))
        .map(|(title, table)| TitledTable {
            title: if ed.tables.len() > 1 {
                title
            } else {
                String::new()
            },
            table,
        })
        .collect();
    form_data(ctx, run, frame, header(ctx, run)?, tables)
}

/// The file name of a form: «Баланс (форма № 1-м) ТОВ «…» 31.12.2026».
fn file_name(ctx: &PrintCtx<'_>, run: &FormRun) -> Result<String> {
    let name = ctx.catalog_item_of(Organization::CODE, &run.org)?.name;
    Ok(format!(
        "{} (форма № {}) {name} {}",
        run.edition.title,
        run.edition.form,
        format::date(run.period.to)
    ))
}

/// The print source of a line form.
pub fn line_form_source(
    ctx: &PrintCtx<'_>,
    run: &FormRun,
    header_base: Option<&Requisites>,
) -> Result<PrintSource> {
    let data = line_form_data(ctx, run, header_base)?;
    Ok(data::source(LINES_TEMPLATE, &data, file_name(ctx, run)?)?
        .with_file(STATEMENTS_TYP_PATH, STATEMENTS_TYP))
}

pub(crate) fn table_form_source(
    ctx: &PrintCtx<'_>,
    run: &FormRun,
    only: Option<&str>,
) -> Result<PrintSource> {
    let data = table_form_data(ctx, run, only)?;
    Ok(data::source(TABLES_TEMPLATE, &data, file_name(ctx, run)?)?
        .with_file(STATEMENTS_TYP_PATH, STATEMENTS_TYP))
}

pub(crate) fn report_params<'p>(input: &'p PrintInput<'_>, what: &str) -> Result<&'p Value> {
    match input {
        PrintInput::Report { params, .. } => Ok(params),
        PrintInput::Document(_) | PrintInput::CatalogItem(_) => Err(Error::internal(format!(
            "форма «{what}» друкується зі звіту"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn period_labels() {
        let d = |s: &str| kernel::parse_date(s).unwrap();
        assert_eq!(
            statement_period_label(d("2026-01-01"), d("2026-12-31")),
            "за 2026 рік"
        );
        assert_eq!(
            statement_period_label(d("2026-01-01"), d("2026-09-30")),
            "за 9 місяців 2026 р."
        );
        assert_eq!(
            statement_period_label(d("2026-01-01"), d("2026-03-31")),
            "за I квартал 2026 р."
        );
        assert_eq!(
            statement_period_label(d("2026-01-05"), d("2026-01-20")),
            "за період з 05.01.2026 по 20.01.2026"
        );
        assert_eq!(
            settlement_of("03150, м. Київ, вул. Прикладна, 1"),
            "м. Київ"
        );
    }

    #[test]
    fn legal_forms_and_settlements() {
        assert_eq!(
            legal_form_by_name("Товариство з обмеженою відповідальністю «Приклад Трейд»"),
            Some(("240", "Товариство з обмеженою відповідальністю"))
        );
        assert_eq!(legal_form_by_name("ФОП Коваленко"), None);
        assert_eq!(
            settlement_of("03150, м. Київ, вул. Прикладна, 1, оф. 12"),
            "м. Київ"
        );
        assert_eq!(settlement_of("вул. Без міста, 1"), "");
    }
}
