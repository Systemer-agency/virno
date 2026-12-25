//! The «Звітний новий» and «Уточнюючий» of J0500111 / J0500110 and F0500111: Д1 and 4ДФ (ФІЗ-Д1 and
//! ФІЗ-4ДФ of every month of the quarter) have only the rows being corrected (for Д5 see
//! [`super::d5::corrections`]).
//!
//! For a ФОП (розд. III, підрозд. 3) the rules are the same, but the numbers of the points differ
//! ([`INDIVIDUAL`]): п. 6 covers only the rows being corrected, «1» / «0», the quantitative
//! indicators and the accrual types 2 and 3 of a «Уточнюючий»; п. 7, what counts as filed; п. 8,
//! the annexes not being corrected are not filed; п. 9 пп. 1, the difference in рядках 1–3, 7 of
//! the month's accrual section; п. 9 пп. 2, 6, the accrual types 3 and 2; п. 9 пп. 7, requisites
//! and sums together; п. 10, ФІЗ-4ДФ by п. 11 підрозд. 3 розд. II. A month is a column of the main
//! part (`G3`, `G4`, `G5`) and the `HNM` of the annexes.
//!
//! Порядок № 4 у ред. № 243, розд. II, підрозд. 3 (zakon.rada.gov.ua z0111-15):
//!
//! * п. 7 абз. 1, 2: the «Звітний новий» and «Уточнюючий» calculations «подаються на підставі
//!   інформації з раніше поданих Розрахунків ЮО і містять інформацію лише за рядками з реквізитами
//!   або сумами …, які уточнюються»;
//! * п. 7 абз. 3–5: to exclude a row, «повторити всі графи такого рядка і у відповідній графі
//!   додатків указати „1“»; to enter one, «повністю заповнити всі його графи і … указати „0“»; to
//!   replace one, two rows, «1», then «0»;
//! * п. 7 абз. 6: the quantitative indicators 091, 091.1, 092 are corrected only by a «Звітний
//!   новий»: «в необхідному рядку заповнюється новий показник, а рядки, які не потребують
//!   виправлення, — не заповнюються»;
//! * п. 7 абз. 7: «Заповнення „Уточнюючого“ … при коригуванні сум єдиного внеску проводиться з
//!   використанням типів нарахувань 2 та 3 …, при цьому положення … абзацах третьому, четвертому та
//!   п'ятому цього пункту, для коригування сум єдиного внеску не застосовуються»;
//! * п. 8: what counts as filed is «всі прийняті … Розрахунки ЮО з типом „Звітний“ та „Звітний
//!   новий“, тобто первинні дані та всі проведені коригування»;
//! * п. 9: «додатки, інформація щодо яких не коригується, у рядку 06 не вказуються та відповідно не
//!   подаються»;
//! * п. 10 пп. 1: the Д1 data excluded and included in a «Звітний новий» change рядки 1–3, 7 of
//!   розділу I by the difference, «допускається відображення … зі знаком „–“»;
//! * п. 10 пп. 5: an error only in the requisites of Д1 is rows «1» / «0», in a «Уточнюючий» too;
//! * п. 10 пп. 6: a «Уточнюючий» with ESV sums: an increase goes «з типом нарахувань 2», a decrease
//!   «з типом нарахувань 3»; пп. 7: requisites and sums together take first a «Уточнюючий» with the
//!   requisites, «потім» a «Уточнюючий» for the sums;
//! * п. 11 пп. 1: 4ДФ, розділ I: to exclude a row, «у графі 10 указати „1“»; to enter one, «„0“»;
//!   to replace one, two rows.
//!
//! chekchek reads what the tax office already holds for the period from the files of the journal of
//! submissions (filed, not rejected), as it does for Д5. The rows are compared as they are written
//! to the file: the texts through the windows-1251 substitutions, the numbers without trailing
//! zeros.

use std::collections::BTreeMap;

use engine::notice::Notice;
use engine::prelude::*;
use kernel::{Amount, Rounding};
use regforms::{DocState, FieldValue, FillRequest, Filled, FormData};

use super::d5::RowMark;
use crate::payroll::rules::notices::PayrollFormNotice;

/// Графа 25 «Ознака (0,1)» Д1 (Порядок № 4, розд. II, підрозд. 2, п. 1: «Графа заповнюється лише
/// для „Звітного нового“ та „Уточнюючого“ Розрахунків ЮО»).
pub const MARK_D1: &str = "T1RXXXXG25";
/// Графа 10 «Ознака (0,1)» of 4ДФ (the same place, п. 4; `T1RXXXXG09` in the XSD).
pub const MARK_DF: &str = "T1RXXXXG09";

/// The columns of розділ I of the annexes (`T1RXXXXG…`).
const ROW: &str = "T1RXXXX";
/// Д1 графа 09: the code of the accrual type.
const D1_TYPE: &str = "T1RXXXXG9";
/// Д1 графи 16–20: the sums of a row (16 is the amount accrued, 17 the part within the maximum
/// amount, 18 the difference up to the minimum, 19 the amount withheld, 20 the ESV accrued).
const D1_SUMS: [&str; 5] = ["T1RXXXXG16", D1_G17, D1_G18, "T1RXXXXG19", D1_G20];
/// Д1 графа 17: the wages accrued within the maximum amount.
const D1_G17: &str = "T1RXXXXG17";
/// Д1 графа 18: the difference between the minimum wage and the wages actually accrued.
const D1_G18: &str = "T1RXXXXG18";
/// Д1 графа 20: the amount of ESV accrued.
const D1_G20: &str = "T1RXXXXG20";
/// Д1 графи 12–15: the days of a row.
const D1_DAYS: [&str; 4] = ["T1RXXXXG12", "T1RXXXXG13", "T1RXXXXG14", "T1RXXXXG15"];
/// Д1: what makes a row of a person — РНОКПП (07), the category (08), the accrual type (09), the
/// month and year (10).
const D1_PERSON: [&str; 5] = [
    "T1RXXXXG7S",
    "T1RXXXXG8",
    D1_TYPE,
    "T1RXXXXG101",
    "T1RXXXXG102",
];
/// Порядок № 4, розд. II, підрозд. 2, п. 1, коди типу нарахувань: «2 — сума заробітної плати …,
/// нарахована у попередніх звітних (податкових) періодах …, на яку … самостійно донараховано
/// суму єдиного внеску»; «3 — … самостійно зменшено зайво нараховану суму єдиного внеску».
const KTN_INCREASE: u32 = 2;
const KTN_DECREASE: u32 = 3;
/// «13 — сума різниці між розміром мінімальної заробітної плати та фактично нарахованою заробітною
/// платою».
const KTN_DIFFERENCE: u32 = 13;
/// «Усього» of Д1 and 4ДФ: the total and its column.
const D1_TOTALS: [(&str, &str); 4] = [
    ("R01G16", "T1RXXXXG16"),
    ("R01G17", "T1RXXXXG17"),
    ("R01G18", "T1RXXXXG18"),
    ("R01G20", "T1RXXXXG20"),
];
const DF_TOTALS: [(&str, &str); 6] = [
    ("R01G03A", "T1RXXXXG03A"),
    ("R01G03", "T1RXXXXG03"),
    ("R01G04A", "T1RXXXXG04A"),
    ("R01G04", "T1RXXXXG04"),
    ("R01G5A", "T1RXXXXG5A"),
    ("R01G5", "T1RXXXXG5"),
];

/// The forms of one edition of the report, its months and the norms the remarks cite.
pub struct Codes<'a> {
    pub main: &'a str,
    pub d1: &'a str,
    pub df: &'a str,
    /// The months of the report: one for J0500111 (monthly), three for F0500111 (quarterly with
    /// the breakdown by months — Порядок № 4, розд. III, підрозд. 1; ФІЗ-Д1 and ФІЗ-4ДФ on every
    /// month, `HNM` 1–3).
    pub months: Vec<Month<'a>>,
    /// Рядок 06 of the main part: the flag of Д1 and of 4ДФ (`…G3`; the count — `…G4`).
    pub r06_d1: &'a str,
    pub r06_df: &'a str,
    /// The number of a Д1 among the Д1 annexes of the package (F0500111: `HNUM1`), renumbered over
    /// the annexes that are kept. `None` if the edition has one Д1.
    pub d1_number: Option<&'a str>,
    pub rules: Rules,
}

/// One month of the report: its column of the main part and its annexes Д1 / 4ДФ.
pub struct Month<'a> {
    /// The column of розділ I and of the quantitative lines: `G3` for J0500111; `G3`, `G4`, `G5`
    /// for the months of the quarter in F0500111.
    pub column: &'a str,
    /// `HNM` of the annexes of the month (F0500111: 1–3). `None` if the edition has one month and
    /// its annexes have no `HNM`.
    pub hnm: Option<u32>,
    /// The quantitative lines, by group: a group is written whole when one of its lines changed
    /// (J0500110: рядок 103 = 106 + 107).
    pub quantities: &'a [&'a [&'a str]],
    /// An empty annex Д1 / 4ДФ of the month (its required header fields), for a corrective that
    /// only excludes rows of an annex the books no longer give.
    pub empty_d1: FormData,
    pub empty_df: FormData,
}

/// What depends on who files the report: the names of the annexes and the points of Порядок № 4
/// that the remarks cite (the rules are the same, the points differ).
#[derive(Debug, Clone, Copy)]
pub struct Rules {
    pub d1_name: &'static str,
    pub df_name: &'static str,
    /// «розд. II, підрозд. 3» (a legal entity) or «розд. III, підрозд. 3» (an individual).
    pub subsection: &'static str,
    /// Only the rows that are corrected: п. 7 (II) / п. 6 (III).
    pub rows: &'static str,
    /// The annexes not corrected are not filed: п. 9 (II) / п. 8 (III).
    pub annexes: &'static str,
    /// When the requisites and the sums of Д1 change at once, it takes two «Уточнюючих»: п. 10
    /// пп. 7 (II) / п. 9 пп. 7 (III).
    pub both: &'static str,
}

/// J0500111 / J0500110 — a legal entity (Порядок № 4, розд. II, підрозд. 3).
pub const LEGAL_ENTITY: Rules = Rules {
    d1_name: "Д1",
    df_name: "4ДФ",
    subsection: "розд. II, підрозд. 3",
    rows: "п. 7",
    annexes: "п. 9",
    both: "п. 10 пп. 7",
};

/// F0500111 — a ФОП (Порядок № 4, розд. III, підрозд. 3: п. 6 — the rows and the types of
/// accruals 2, 3 of a «Уточнюючий»; п. 8 — the annexes; п. 9 — ФІЗ-Д1; п. 10 — ФІЗ-4ДФ by п. 11
/// підрозд. 3 розд. II).
pub const INDIVIDUAL: Rules = Rules {
    d1_name: "ФІЗ-Д1",
    df_name: "ФІЗ-4ДФ",
    subsection: "розд. III, підрозд. 3",
    rows: "п. 6",
    annexes: "п. 8",
    both: "п. 9 пп. 7",
};

/// A row of розділ I of Д1 or 4ДФ: its cells by tag (as built, or as read back from a filed
/// file — text).
#[derive(Debug, Clone, PartialEq)]
struct Row(BTreeMap<String, FieldValue>);

/// A cell as it is written to the file, or `None` if it is not written.
fn canon(v: &FieldValue) -> Option<String> {
    match v {
        FieldValue::Flag(false) => None,
        FieldValue::Flag(true) => Some("1".into()),
        FieldValue::Date(d) => Some(d.format("%d%m%Y").to_string()),
        FieldValue::Number(d) => Some(d.normalize().to_string()),
        FieldValue::Text(s) => {
            let t = s.trim();
            if t.is_empty() {
                return None;
            }
            // «01102026» (a date) and «0123456789» (a РНОКПП) stay text.
            let leading_zero = t.len() > 1 && t.starts_with('0') && !t.starts_with("0.");
            if !leading_zero && let Some(d) = FieldValue::Text(t.to_string()).as_decimal() {
                return Some(d.normalize().to_string());
            }
            let w = regforms::cp1251::prepare(t).unwrap_or_else(|_| t.to_string());
            Some(w.trim().to_string())
        }
    }
}

impl Row {
    fn text(&self, tag: &str) -> String {
        // saturate: a cell not written is empty text — as in the file
        self.0.get(tag).and_then(canon).unwrap_or_default()
    }

    fn amount(&self, tag: &str) -> Amount {
        self.0
            .get(tag)
            .and_then(FieldValue::as_decimal)
            .map(Amount::new)
            // saturate: an empty sum is 0 (the zero sums are not written to the file)
            .unwrap_or(Amount::ZERO)
    }

    fn mark(&self, tag: &str) -> Option<RowMark> {
        match self.text(tag).as_str() {
            "0" => Some(RowMark::Enter),
            "1" => Some(RowMark::Exclude),
            _ => None,
        }
    }

    /// The written values of the row without the columns `skip`.
    fn key(&self, skip: &dyn Fn(&str) -> bool) -> Key {
        self.0
            .iter()
            .filter(|(t, _)| !skip(t))
            .filter_map(|(t, v)| canon(v).map(|c| (t.clone(), c)))
            .collect()
    }

    fn with(mut self, tag: &str, v: impl Into<FieldValue>) -> Row {
        self.0.insert(tag.to_string(), v.into());
        self
    }

    fn without(mut self, tags: &[&str]) -> Row {
        for t in tags {
            self.0.remove(*t);
        }
        self
    }

    fn marked(&self, tag: &str, mark: RowMark) -> Row {
        self.clone().with(tag, mark.code())
    }

    fn ktn(&self) -> Option<u32> {
        // saturate: an empty графа 09 is no code of accrual type
        self.text(D1_TYPE).parse().ok()
    }

    fn is_adjustment(&self) -> bool {
        matches!(self.ktn(), Some(KTN_INCREASE | KTN_DECREASE))
    }

    fn has_sums(&self) -> bool {
        D1_SUMS.iter().any(|t| !self.amount(t).is_zero())
    }

    /// The person of the row for the remarks: прізвище, ім'я, по батькові (Д1) or РНОКПП.
    fn who(&self) -> String {
        let name = ["T1RXXXXG111S", "T1RXXXXG112S", "T1RXXXXG113S"]
            .iter()
            .map(|t| self.text(t))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if name.is_empty() {
            self.text("T1RXXXXG02")
        } else {
            name
        }
    }
}

/// The written values of a row ([`Row::key`]).
type Key = Vec<(String, String)>;

fn rows_of(data: &FormData) -> Vec<Row> {
    let mut by: BTreeMap<u32, BTreeMap<String, FieldValue>> = BTreeMap::new();
    for (tag, cells) in data.rows.iter().filter(|(t, _)| t.starts_with(ROW)) {
        for (n, v) in cells {
            by.entry(*n).or_default().insert(tag.clone(), v.clone());
        }
    }
    by.into_values().map(Row).collect()
}

/// Writes `rows` as розділ I of `data` (renumbered) with the «Усього» of its columns: the sum of
/// each column, as in a «Звітний» (the form has no other rule for the total of a corrective;
/// unverified against the controls of the ДПС).
fn put_rows(data: &mut FormData, rows: &[Row], totals: &[(&str, &str)]) {
    data.rows.retain(|t, _| !t.starts_with(ROW));
    for (n, r) in (1_u32..).zip(rows) {
        for (tag, v) in &r.0 {
            data.cell(tag, n, v.clone());
        }
    }
    for (total, col) in totals {
        let sum: Amount = rows.iter().map(|r| r.amount(col)).sum();
        data.set(total, sum);
    }
}

/// Within a person, exclusions come first (п. 7 абз. 5: «в першому рядку … „1“ — рядок на
/// виключення, а в другому — „0“ — рядок на введення»). The persons (`id` is the РНОКПП) are
/// ordered by `label`, taking the first one among the person's rows, so a corrected surname keeps
/// the two rows of the person together.
fn sort(rows: &mut [Row], mark: &str, id: &dyn Fn(&Row) -> String, label: &dyn Fn(&Row) -> String) {
    let mut first: BTreeMap<String, String> = BTreeMap::new();
    for r in rows.iter() {
        let l = label(r);
        let e = first.entry(id(r)).or_insert_with(|| l.clone());
        if l < *e {
            *e = l;
        }
    }
    rows.sort_by_cached_key(|r| {
        let i = id(r);
        (
            // saturate: every id is in `first` (filled from the same rows above)
            first.get(&i).cloned().unwrap_or_default(),
            i,
            r.mark(mark) != Some(RowMark::Exclude),
        )
    });
}

fn d1_id(r: &Row) -> String {
    r.text("T1RXXXXG7S")
}

fn d1_label(r: &Row) -> String {
    // The surname and the first name in the order of the Ukrainian alphabet.
    engine::catalog::uk_sort_key(&format!(
        "{} {}",
        r.text("T1RXXXXG111S"),
        r.text("T1RXXXXG112S")
    ))
}

fn df_id(r: &Row) -> String {
    r.text("T1RXXXXG02")
}

/// The rows of `current` the tax office does not hold are entered («0»); the rows it holds that
/// the books no longer give are excluded («1», all graphs repeated); a changed row is both; equal
/// rows are not repeated (п. 7 абз. 1–5; 4ДФ — п. 11 пп. 1).
fn marked_corrections(current: &[Row], held: &[Row], mark: &str) -> Vec<Row> {
    let skip = |t: &str| t == mark;
    let mut pool: Vec<Option<(Key, &Row)>> = held.iter().map(|r| Some((r.key(&skip), r))).collect();
    let mut out = Vec::new();
    for r in current {
        let k = r.key(&skip);
        match pool
            .iter()
            .position(|h| h.as_ref().is_some_and(|(hk, _)| *hk == k))
        {
            Some(i) => pool[i] = None,
            None => out.push(r.marked(mark, RowMark::Enter)),
        }
    }
    out.extend(
        pool.into_iter()
            .flatten()
            .map(|(_, r)| r.marked(mark, RowMark::Exclude)),
    );
    out
}

/// The rows of КТН 2 (the increases) and 3 (the decreases) that turn the ESV sums of `held` into
/// those of `current` (п. 7 абз. 7, п. 10 пп. 6). They have the graphs of the row without its days
/// (the days are already held), and each sum goes by the sign of its change.
fn adjustments(current: &Row, held: &Row) -> Vec<Row> {
    let base = current
        .clone()
        .without(&D1_SUMS)
        .without(&D1_DAYS)
        .without(&[MARK_D1]);
    let mut up = base.clone().with(D1_TYPE, KTN_INCREASE);
    let mut down = base.with(D1_TYPE, KTN_DECREASE);
    for tag in D1_SUMS {
        let d = current.amount(tag) - held.amount(tag);
        if d > Amount::ZERO {
            up = up.with(tag, d);
        } else if d < Amount::ZERO {
            down = down.with(tag, -d);
        }
    }
    [up, down].into_iter().filter(Row::has_sums).collect()
}

/// Takes out the pairs of a row of `cur` and a row of `hel` that are `same`.
fn pair(
    cur: &mut [Option<&Row>],
    hel: &mut [Option<&Row>],
    same: &dyn Fn(&Row, &Row) -> bool,
) -> Vec<(Row, Row)> {
    let mut out = Vec::new();
    for c in cur.iter_mut() {
        let Some(cr) = *c else { continue };
        if let Some(h) = hel.iter_mut().find(|h| h.is_some_and(|hr| same(cr, hr)))
            && let Some(hr) = h.take()
        {
            out.push((cr.clone(), hr.clone()));
            *c = None;
        }
    }
    out
}

/// The rows with the difference up to the minimum wage (КТН 13) added back to the row of the same
/// person, category and month. A «Уточнюючий» has one КТН 2 / 3 row for them ([`fold`] reads it
/// back so), and a Д1 filed by chekchek 0.23.0, with the difference in the wage row, holds the same
/// sums: nothing to correct.
fn with_differences(rows: &[Row]) -> Vec<Row> {
    let who = |r: &Row| {
        ["T1RXXXXG7S", "T1RXXXXG8", "T1RXXXXG101", "T1RXXXXG102"]
            .iter()
            .map(|t| r.text(t))
            .collect::<Vec<_>>()
    };
    let is_difference = |r: &Row| r.ktn() == Some(KTN_DIFFERENCE);
    let mut out: Vec<Row> = rows.iter().filter(|r| !is_difference(r)).cloned().collect();
    for d in rows.iter().filter(|r| is_difference(r)) {
        // The row of the wages first: a month with vacation pay has a КТН 10 row too.
        let to = out
            .iter()
            .position(|r| r.ktn().is_none() && who(r) == who(d))
            .or_else(|| {
                out.iter()
                    .position(|r| !r.is_adjustment() && !is_difference(r) && who(r) == who(d))
            });
        match to {
            Some(i) => {
                for t in D1_SUMS {
                    let sum = out[i].amount(t) + d.amount(t);
                    if !sum.is_zero() {
                        out[i] = out[i].clone().with(t, sum);
                    }
                }
            }
            None => out.push(d.clone()),
        }
    }
    out
}

/// Д1 of a «Уточнюючий» (п. 7 абз. 7, п. 10 пп. 5–7):
/// * a row where only the ESV sums changed gives rows of КТН 2 / 3 with the differences, without
///   marks;
/// * a row whose requisites changed is excluded («1») and entered («0») with the sums held; the
///   sums, if they changed too, go to the next «Уточнюючий» after this one is accepted (пп. 7:
///   «Спочатку … коригування реквізитів … Потім формується Розрахунок ЮО з типом „Уточнюючий“ для
///   коригування показників з єдиного внеску»);
/// * a missed row gives КТН 2 with its sums (пп. 6: «включив відомості, … які не були вчасно
///   внесені, … із типом нарахувань 2»); a row filed in error gives КТН 3 with its sums («виключив
///   відомості … — з типом нарахувань 3»); a row without sums gives «0» / «1».
fn d1_clarifying(current: &[Row], held: &[Row]) -> (Vec<Row>, Vec<String>) {
    let all = |t: &str| t == MARK_D1;
    let requisites = |t: &str| t == MARK_D1 || D1_SUMS.contains(&t);
    let person = |r: &Row| D1_PERSON.iter().map(|t| r.text(t)).collect::<Vec<_>>();
    let (current, held) = (&with_differences(current), &with_differences(held));
    let mut cur: Vec<Option<&Row>> = current.iter().map(Some).collect();
    let mut hel: Vec<Option<&Row>> = held.iter().map(Some).collect();
    // The same row: there is nothing to correct.
    pair(&mut cur, &mut hel, &|a, b| a.key(&all) == b.key(&all));
    let mut out = Vec::new();
    let mut remarks = Vec::new();
    // the sums only
    for (c, h) in pair(&mut cur, &mut hel, &|a, b| {
        a.key(&requisites) == b.key(&requisites)
    }) {
        out.extend(adjustments(&c, &h));
    }
    // The rows whose requisites (and maybe sums) changed.
    for (c, h) in pair(&mut cur, &mut hel, &|a, b| person(a) == person(b)) {
        out.push(h.marked(MARK_D1, RowMark::Exclude));
        let mut entered = c.clone().without(&D1_SUMS);
        for t in D1_SUMS {
            if let Some(v) = h.0.get(t) {
                entered = entered.with(t, v.clone());
            }
        }
        out.push(entered.marked(MARK_D1, RowMark::Enter));
        if D1_SUMS.iter().any(|t| c.amount(t) != h.amount(t)) {
            remarks.push(c.who());
        }
    }
    for c in cur.into_iter().flatten() {
        if c.has_sums() {
            out.push(c.clone().with(D1_TYPE, KTN_INCREASE));
        } else {
            out.push(c.marked(MARK_D1, RowMark::Enter));
        }
    }
    for h in hel.into_iter().flatten() {
        if h.has_sums() {
            out.push(
                h.clone()
                    .without(&D1_DAYS)
                    .without(&[MARK_D1])
                    .with(D1_TYPE, KTN_DECREASE),
            );
        } else {
            out.push(h.marked(MARK_D1, RowMark::Exclude));
        }
    }
    (out, remarks)
}

/// A filed КТН 2 / 3 row of a «Уточнюючий» changes the sums of the row that the tax office holds
/// for the person (РНОКПП, категорія, місяць). A missed person entered with КТН 2 is held as an
/// ordinary row.
fn fold(base: &mut Vec<Row>, r: &Row) {
    let decrease = r.ktn() == Some(KTN_DECREASE);
    let who = |x: &Row| {
        ["T1RXXXXG7S", "T1RXXXXG8", "T1RXXXXG101", "T1RXXXXG102"]
            .iter()
            .map(|t| x.text(t))
            .collect::<Vec<_>>()
    };
    let me = who(r);
    let Some(i) = base.iter().position(|b| !b.is_adjustment() && who(b) == me) else {
        if !decrease {
            base.push(r.clone().without(&[D1_TYPE, MARK_D1]));
        }
        return;
    };
    let had = base[i].has_sums();
    for t in D1_SUMS {
        let v = if decrease {
            base[i].amount(t) - r.amount(t)
        } else {
            base[i].amount(t) + r.amount(t)
        };
        if v.is_zero() {
            base[i].0.remove(t);
        } else {
            base[i].0.insert(t.to_string(), v.into());
        }
    }
    if had && !base[i].has_sums() {
        base.remove(i);
    }
}

/// Applies the rows of an annex of one filed package (in filing order) to what the tax office
/// holds (п. 8).
fn apply_filed(base: &mut Vec<Row>, rows: Vec<Row>, mark: &str, state: DocState, d1: bool) {
    if state == DocState::Original {
        *base = rows.into_iter().map(|r| r.without(&[mark])).collect();
        return;
    }
    if rows.is_empty() {
        return;
    }
    // The Д1 of a corrective made before this rule has all the rows of the month and no графа 25:
    // it replaces the rows, as Д5 does (`d5::filed_rows`). A «Уточнюючий» of КТН 2 / 3 rows only
    // adjusts the sums.
    if d1 && rows.iter().all(|r| r.mark(mark).is_none()) {
        if state == DocState::Clarifying && rows.iter().all(Row::is_adjustment) {
            for r in &rows {
                fold(base, r);
            }
        } else {
            *base = rows;
        }
        return;
    }
    let skip = |t: &str| t == mark;
    for r in rows {
        match r.mark(mark) {
            Some(RowMark::Exclude) => {
                let k = r.key(&skip);
                if let Some(i) = base.iter().position(|b| b.key(&skip) == k) {
                    base.remove(i);
                }
            }
            None if d1 && r.is_adjustment() => fold(base, &r),
            // The 4ДФ of a corrective made before this rule has графа 10 «0» in every row: the tax
            // office entered every row, so it holds them twice, and the next corrective excludes
            // the repeated ones.
            _ => base.push(r.without(&[mark])),
        }
    }
}

/// What the tax office holds for the period after every filed (not rejected) package, in filing
/// order: the rows of Д1 and 4ДФ of every month and the values of the main part.
struct Held {
    /// By the months of [`Codes::months`]: the rows of Д1 and of 4ДФ.
    months: Vec<(Vec<Row>, Vec<Row>)>,
    main: BTreeMap<String, Amount>,
}

/// Розділ I of the main part in the column of a month: `R01…G3` (рядки 1–7 з підрядками).
fn section_one(tag: &str, column: &str) -> bool {
    tag.starts_with("R01") && tag.ends_with(column)
}

/// The month of an annex in `months`, found by its `HNM` (as built or as read back from a file). An
/// edition of one month without `HNM` takes every annex.
fn month_of(months: &[Month<'_>], data: &FormData) -> Option<usize> {
    if let [only] = months
        && only.hnm.is_none()
    {
        return Some(0);
    }
    let hnm: u32 = data.values.get("HNM").and_then(canon)?.parse().ok()?;
    months.iter().position(|m| m.hnm == Some(hnm))
}

fn held(ctx: &ReadCtx<'_>, req: &FillRequest, codes: &Codes<'_>) -> Result<Option<Held>> {
    let mut out: Option<Held> = None;
    let quantity = |t: &str| {
        codes
            .months
            .iter()
            .any(|m| m.quantities.iter().any(|g| g.contains(&t)))
    };
    let in_section_one = |t: &str| codes.months.iter().any(|m| section_one(t, m.column));
    let no_rows = || -> Vec<(Vec<Row>, Vec<Row>)> {
        codes
            .months
            .iter()
            .map(|_| (Vec::new(), Vec::new()))
            .collect()
    };
    for package in regforms::journal::filed_packages(ctx, &req.org, &[codes.main])? {
        let Some((main, _)) = package.iter().find(|(s, _)| s.id == s.package_id) else {
            continue;
        };
        if main.period != req.period {
            continue;
        }
        let state = main.state;
        let mut main_data = None;
        // saturate: an annex not filed with the package has no rows (п. 9 / п. 8): a month
        // without its Д1 or 4ДФ in the package keeps empty rows
        let mut annexes = no_rows();
        for (s, bytes) in &package {
            let is_d1 = s.form == codes.d1;
            if s.form != codes.main && !is_d1 && s.form != codes.df {
                continue;
            }
            let data = regforms::filed::read_form(&s.form, bytes).map_err(|e| {
                Error::business(format!(
                    "Поданий розрахунок (файл {}) не прочитано: {e}",
                    s.file_name
                ))
            })?;
            if s.form == codes.main {
                main_data = Some(data);
                continue;
            }
            let Some(i) = month_of(&codes.months, &data) else {
                continue;
            };
            let rows = rows_of(&data);
            if is_d1 {
                annexes[i].0.extend(rows);
            } else {
                annexes[i].1.extend(rows);
            }
        }
        let h = out.get_or_insert_with(|| Held {
            months: no_rows(),
            main: BTreeMap::new(),
        });
        // A corrective of the full rows (made before this rule) states the values of the period,
        // and a corrective of the changed rows states the difference (п. 10 пп. 1 / п. 9 пп. 1).
        let full = state == DocState::New
            && annexes.iter().any(|(d1, _)| !d1.is_empty())
            && annexes
                .iter()
                .all(|(d1, _)| d1.iter().all(|r| r.mark(MARK_D1).is_none()));
        if let Some(m) = &main_data {
            let value = |t: &str| {
                m.values
                    .get(t)
                    .and_then(FieldValue::as_decimal)
                    .map(Amount::new)
            };
            match state {
                DocState::Original => {
                    h.main = m
                        .values
                        .keys()
                        .filter(|t| in_section_one(t) || quantity(t))
                        .filter_map(|t| value(t).map(|v| (t.clone(), v)))
                        .collect();
                }
                DocState::New => {
                    if full {
                        h.main.retain(|t, _| !in_section_one(t));
                    }
                    for t in m.values.keys() {
                        let Some(v) = value(t) else { continue };
                        if in_section_one(t) {
                            *h.main.entry(t.clone()).or_default() += v;
                        } else if quantity(t) {
                            h.main.insert(t.clone(), v);
                        }
                    }
                }
                // A «Уточнюючий» corrects the ESV by рядки 4, 6, not the period rows.
                DocState::Clarifying => {}
            }
        }
        for (i, (d1, df)) in annexes.into_iter().enumerate() {
            apply_filed(&mut h.months[i].0, d1, MARK_D1, state, true);
            apply_filed(&mut h.months[i].1, df, MARK_DF, state, false);
        }
    }
    Ok(out)
}

/// Whether the ESV of `r` is at the rate of a person with a disability (8,41 %, ч. 13 ст. 8 Закону
/// № 2464-VI), which counts it in рядки 4.1.1 / 6.1.1. It is if графа 20 of the row is nearer to
/// графи 17 + 18 at `payroll.esv_rate_disabled` than at `esv_rate` of its month.
fn at_disabled_rate(ctx: &ReadCtx<'_>, r: &Row) -> Result<bool> {
    let base = r.amount(D1_G17) + r.amount(D1_G18);
    if base.is_zero() {
        return Ok(false);
    }
    let (Ok(m), Ok(y)) = (
        r.text("T1RXXXXG101").parse::<u32>(),
        r.text("T1RXXXXG102").parse::<i32>(),
    ) else {
        return Ok(false);
    };
    let Some(day) = chrono::NaiveDate::from_ymd_opt(y, m, 1) else {
        return Ok(false);
    };
    let esv = r.amount(D1_G20);
    // Before 01.01.2016 not in force: the payroll of those periods is refused.
    let esv_rate = engine::norms::keys::ESV_RATE
        .on(ctx, day)?
        .ok_or_else(|| Error::business(engine::norms::keys::PAYROLL_BEFORE_2016))?;
    let full = base.percent(esv_rate, Rounding::Kopeck);
    let disabled = base.percent(
        crate::payroll::model::norms::ESV_RATE_DISABLED.on(ctx, day)?,
        Rounding::Kopeck,
    );
    Ok((esv - disabled).abs() < (esv - full).abs())
}

fn set_or_clear(main: &mut FormData, tag: &str, v: Amount) {
    if v.is_zero() {
        main.values.remove(tag);
    } else {
        main.set(tag, v);
    }
}

/// The corrected rows of one month: Д1 and 4ДФ, the annexes as built (or empty) to write them into.
struct MonthRows {
    d1: Vec<Row>,
    df: Vec<Row>,
    d1_data: FormData,
    df_data: FormData,
    /// Д1 rows whose details and sums both changed (a «Уточнюючий»).
    both: Vec<String>,
}

/// Розділ I of the main part for one month is corrected as the difference with what was filed
/// (`Звітний новий`, п. 10 пп. 1 / п. 9 пп. 1) or by рядки 4, 6 of the КТН 2 / 3 rows
/// (`Уточнюючий`). A quantitative line is written only if it changed, and only in a «Звітний
/// новий».
fn correct_main(
    ctx: &ReadCtx<'_>,
    state: DocState,
    month: &Month<'_>,
    d1_rows: &[Row],
    held: &BTreeMap<String, Amount>,
    main: &mut FormData,
) -> Result<()> {
    let col = month.column;
    let current: BTreeMap<String, Amount> = main
        .values
        .iter()
        .filter(|(t, _)| section_one(t, col))
        .filter_map(|(t, v)| v.as_decimal().map(|d| (t.clone(), Amount::new(d))))
        .collect();
    main.values.retain(|t, _| !section_one(t, col));
    match state {
        DocState::Clarifying => {
            // The quantitative indicators are corrected only by a new reporting calculation
            // («Звітним новим»; п. 7 абз. 6 / п. 6 абз. 6). ЄСВ goes to рядки 4.1 / 6.1 from графи
            // 20 of the КТН 2 / 3 rows (розд. II, підрозд. 1 / розд. III, підрозд. 1: рядки 4.1,
            // 4.1.1, 6.1, 6.1.1; рядок 7 = 3 + 4 − 6).
            for t in month.quantities.iter().flat_map(|g| g.iter()) {
                main.values.remove(*t);
            }
            let (mut up, mut up_dis, mut down, mut down_dis) =
                (Amount::ZERO, Amount::ZERO, Amount::ZERO, Amount::ZERO);
            for r in d1_rows.iter().filter(|r| r.mark(MARK_D1).is_none()) {
                let esv = r.amount(D1_G20);
                let dis = at_disabled_rate(ctx, r)?;
                match r.ktn() {
                    Some(KTN_INCREASE) => {
                        up += esv;
                        if dis {
                            up_dis += esv;
                        }
                    }
                    Some(KTN_DECREASE) => {
                        down += esv;
                        if dis {
                            down_dis += esv;
                        }
                    }
                    _ => {}
                }
            }
            set_or_clear(main, &format!("R0104{col}"), up);
            set_or_clear(main, &format!("R01041{col}"), up);
            set_or_clear(main, &format!("R010411{col}"), up_dis);
            set_or_clear(main, &format!("R0106{col}"), down);
            set_or_clear(main, &format!("R01061{col}"), down);
            set_or_clear(main, &format!("R010611{col}"), down_dis);
            set_or_clear(main, &format!("R0107{col}"), up - down);
        }
        DocState::Original | DocState::New => {
            // п. 10 пп. 1 / п. 9 пп. 1: the lines of розділу I hold the difference from what was
            // filed, which can be negative.
            let tags: std::collections::BTreeSet<&String> = current
                .keys()
                .chain(held.keys().filter(|t| section_one(t, col)))
                .collect();
            for t in tags {
                // saturate: a line not written is 0 (the zero amounts are not written)
                let v = current.get(t).copied().unwrap_or_default()
                    // saturate: the same for the filed line
                    - held.get(t).copied().unwrap_or_default();
                set_or_clear(main, t, v);
            }
            // п. 7 абз. 6 / п. 6 абз. 6: a quantitative indicator is written only if it changed,
            // with its new value.
            for group in month.quantities {
                let changed = group.iter().any(|t| {
                    main.values
                        .get(*t)
                        .and_then(FieldValue::as_decimal)
                        .map(Amount::new)
                        != held.get(*t).copied()
                });
                for t in *group {
                    if !changed {
                        main.values.remove(*t);
                    } else if !main.values.contains_key(*t) {
                        main.set(t, 0u32);
                    }
                }
            }
        }
    }
    Ok(())
}

/// Рядок 06 of an annex: its flag (`…G3`) and the count of its forms (`…G4`). If there are none,
/// neither is written (п. 9 / п. 8: the annexes not corrected are not filed).
fn mark_r06(main: &mut FormData, r06: &str, count: u32) {
    let count_tag = format!("{}G4", r06.trim_end_matches("G3"));
    if count == 0 {
        main.values.remove(r06);
        main.values.remove(&count_tag);
        return;
    }
    main.flag(r06, true);
    main.set(&count_tag, count);
}

/// Fills a «Звітний новий» / «Уточнюючий»: Д1 and 4ДФ of every month get the rows that correct what
/// was filed, and the main part gets the difference (see the module). A «Звітний» is left as built.
/// So is a corrective of a period with nothing filed in the journal, which gets a remark.
pub fn correct_for_state(
    ctx: &ReadCtx<'_>,
    req: &FillRequest,
    codes: Codes<'_>,
    filled: &mut Filled,
) -> Result<()> {
    if req.state == DocState::Original {
        return Ok(());
    }
    let r = codes.rules;
    let (d1n, dfn, sub) = (r.d1_name, r.df_name, r.subsection);
    let period = req.period.label();
    let state = req.state.label();
    let Some(held) = held(ctx, req, &codes)? else {
        filled.notices.push(Notice::new(
            PayrollFormNotice::CorrectiveNothingFiled,
            format!(
                "За {period} у журналі подань немає поданого розрахунку, тож розрахунок «{state}» сформовано з усіма рядками періоду. «Звітний новий» і «Уточнюючий» містять лише рядки, що уточнюють подане раніше (Порядок № 4, {sub}, {}). Якщо розрахунок за цей період подано не з програми, рядки на виключення («1») і на введення («0») складіть за ним самі",
                r.rows
            ),
        ));
        return Ok(());
    };
    // The annexes Д1 and 4ДФ as built, by month; the other annexes (Д5) keep their places and the
    // corrected ones go where the first of them stood.
    let at = filled
        .annexes
        .iter()
        .position(|a| a.code == codes.d1 || a.code == codes.df);
    let mut built: Vec<(Option<FormData>, Option<FormData>)> =
        codes.months.iter().map(|_| (None, None)).collect();
    let mut kept = Vec::new();
    for a in std::mem::take(&mut filled.annexes) {
        let slot = (a.code == codes.d1 || a.code == codes.df)
            .then(|| month_of(&codes.months, &a))
            .flatten();
        match slot {
            Some(i) if a.code == codes.d1 => built[i].0 = Some(a),
            Some(i) => built[i].1 = Some(a),
            None => kept.push(a),
        }
    }
    filled.annexes = kept;
    let mut months = Vec::new();
    for ((month, (d1_built, df_built)), (held_d1, held_df)) in
        codes.months.iter().zip(built).zip(&held.months)
    {
        // saturate: no Д1 of the month in the package — the books give no rows
        let d1_current = d1_built.as_ref().map(rows_of).unwrap_or_default();
        let (mut d1, both) = match req.state {
            DocState::Clarifying => d1_clarifying(&d1_current, held_d1),
            DocState::Original | DocState::New => (
                marked_corrections(&d1_current, held_d1, MARK_D1),
                Vec::new(),
            ),
        };
        sort(&mut d1, MARK_D1, &d1_id, &d1_label);
        // saturate: the same for 4ДФ
        let df_current = df_built.as_ref().map(rows_of).unwrap_or_default();
        let mut df = marked_corrections(&df_current, held_df, MARK_DF);
        sort(&mut df, MARK_DF, &df_id, &df_id);
        correct_main(ctx, req.state, month, &d1, &held.main, &mut filled.main)?;
        months.push(MonthRows {
            d1,
            df,
            // saturate: the empty annex of the month when the books give no rows
            d1_data: d1_built.unwrap_or_else(|| month.empty_d1.clone()),
            df_data: df_built.unwrap_or_else(|| month.empty_df.clone()),
            both,
        });
    }
    // Add Д1 of every month, then 4ДФ (п. 9 / п. 8: an annex with nothing to correct is not filed).
    let mut annexes = Vec::new();
    let mut n_d1 = 0u32;
    for m in months.iter().filter(|m| !m.d1.is_empty()) {
        let mut data = m.d1_data.clone();
        put_rows(&mut data, &m.d1, &D1_TOTALS);
        n_d1 += 1;
        if let Some(tag) = codes.d1_number {
            data.set(tag, n_d1);
        }
        annexes.push(data);
    }
    let mut n_df = 0u32;
    for m in months.iter().filter(|m| !m.df.is_empty()) {
        let mut data = m.df_data.clone();
        put_rows(&mut data, &m.df, &DF_TOTALS);
        n_df += 1;
        annexes.push(data);
    }
    // saturate: no Д1 or 4ДФ built — after the others
    let at = at.unwrap_or(filled.annexes.len()).min(filled.annexes.len());
    filled.annexes.splice(at..at, annexes);
    mark_r06(&mut filled.main, codes.r06_d1, n_d1);
    mark_r06(&mut filled.main, codes.r06_df, n_df);
    let count = |rows: &mut dyn Iterator<Item = &Row>, mark: &str| {
        let (mut ex, mut en, mut all) = (0, 0, 0);
        for r in rows {
            all += 1;
            match r.mark(mark) {
                Some(RowMark::Exclude) => ex += 1,
                Some(RowMark::Enter) => en += 1,
                None => {}
            }
        }
        (ex, en, all - ex - en)
    };
    let (d1_ex, d1_en, d1_adj) = count(&mut months.iter().flat_map(|m| &m.d1), MARK_D1);
    let (df_ex, df_en, _) = count(&mut months.iter().flat_map(|m| &m.df), MARK_DF);
    let mut parts = Vec::new();
    if d1_ex + d1_en + d1_adj > 0 {
        let mut s =
            format!("{d1n} — рядків на виключення («1») {d1_ex}, на введення («0») {d1_en}");
        if d1_adj > 0 {
            s.push_str(&format!(
                ", рядків з кодом типу нарахувань 2 / 3 (уточнення сум єдиного внеску) {d1_adj}"
            ));
        }
        parts.push(s);
    }
    if df_ex + df_en > 0 {
        parts.push(format!(
            "{dfn} — рядків на виключення («1») {df_ex}, на введення («0») {df_en}"
        ));
    }
    filled.notices.push(if parts.is_empty() {
        Notice::new(
            PayrollFormNotice::CorrectiveAnnexesUnchanged,
            format!(
                "Розрахунок «{state}» за {period}: рядки {d1n} і {dfn} збігаються з поданими раніше — ці додатки не подаються (Порядок № 4, {sub}, {})",
                r.annexes
            ),
        )
    } else {
        Notice::new(
            PayrollFormNotice::CorrectiveRowsOnly,
            format!(
                "Розрахунок «{state}» за {period} містить лише рядки, що уточнюють подане раніше: {}. Рядки, які не змінилися, не повторюються (Порядок № 4, {sub}, {})",
                parts.join("; "),
                r.rows
            ),
        )
    });
    let both: Vec<String> = months.into_iter().flat_map(|m| m.both).collect();
    if !both.is_empty() {
        filled.notices.push(Notice::new(
            PayrollFormNotice::CorrectiveRequisitesAndSums,
            format!(
                "«Уточнюючий» за {period}: у {d1n} змінено і реквізити, і суми — {}. Цей розрахунок виправляє реквізити: рядок на виключення («1») і на введення («0») з поданими сумами. Суми єдиного внеску уточніть наступним «Уточнюючим», коли цей приймуть, — рядками з кодом типу нарахувань 2 / 3 (Порядок № 4, {sub}, {})",
                both.join(", "),
                r.both
            ),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn row(cells: &[(&str, &str)]) -> Row {
        Row(cells
            .iter()
            .map(|(t, v)| (t.to_string(), FieldValue::Text(v.to_string())))
            .collect())
    }

    fn d1(rnokpp: &str, name: &str, accrued: &str, esv: &str) -> Row {
        row(&[
            ("T1RXXXXG5", "1"),
            ("T1RXXXXG7S", rnokpp),
            ("T1RXXXXG8", "1"),
            ("T1RXXXXG101", "10"),
            ("T1RXXXXG102", "2026"),
            ("T1RXXXXG111S", name),
            ("T1RXXXXG14", "31"),
            ("T1RXXXXG16", accrued),
            ("T1RXXXXG17", accrued),
            ("T1RXXXXG20", esv),
            ("T1RXXXXG23", "0"),
        ])
    }

    /// A number as written (Number) and as read back from a file (the text «20000.00») give the
    /// same row.
    #[test]
    fn a_row_built_and_the_same_row_read_back_are_equal() {
        let built = Row(BTreeMap::from([
            ("T1RXXXXG16".to_string(), FieldValue::Number(dec!(20000.00))),
            ("T1RXXXXG23".to_string(), FieldValue::Number(dec!(0))),
            (
                "T1RXXXXG06D".to_string(),
                FieldValue::Date(chrono::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap()),
            ),
        ]));
        let read = row(&[
            ("T1RXXXXG16", "20000.00"),
            ("T1RXXXXG23", "0"),
            ("T1RXXXXG06D", "01102026"),
        ]);
        assert_eq!(built.key(&|_| false), read.key(&|_| false));
    }

    /// Only one of three persons has an error, so the new reporting calculation («Звітному новому»)
    /// has only that person's two rows, «1» and «0».
    #[test]
    fn a_renewed_d1_has_only_the_changed_person() {
        let held = vec![
            d1("3000000001", "Андрієнко", "20000.00", "4400.00"),
            d1("3000000002", "Бойко", "20000.00", "4400.00"),
            d1("3000000003", "Василенко", "20000.00", "4400.00"),
        ];
        let mut current = held.clone();
        current[1] = d1("3000000002", "Бойко", "21000.00", "4620.00");
        let mut out = marked_corrections(&current, &held, MARK_D1);
        sort(&mut out, MARK_D1, &d1_id, &d1_label);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].text("T1RXXXXG16"), "20000");
        assert_eq!(out[0].mark(MARK_D1), Some(RowMark::Exclude));
        assert_eq!(out[1].text("T1RXXXXG16"), "21000");
        assert_eq!(out[1].mark(MARK_D1), Some(RowMark::Enter));
    }

    /// «Уточнюючий»: the sums changed and the requisites did not, so there is a КТН 2 row with the
    /// difference, without days and without the mark.
    #[test]
    fn a_clarifying_d1_corrects_the_sums_by_accrual_types_2_and_3() {
        let held = vec![d1("3000000002", "Бойко", "20000.00", "4400.00")];
        let up = vec![d1("3000000002", "Бойко", "21000.00", "4620.00")];
        let (out, both) = d1_clarifying(&up, &held);
        assert!(both.is_empty());
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].text(D1_TYPE), "2");
        assert_eq!(out[0].text("T1RXXXXG16"), "1000");
        assert_eq!(out[0].text("T1RXXXXG20"), "220");
        assert_eq!(out[0].text("T1RXXXXG14"), "");
        assert_eq!(out[0].mark(MARK_D1), None);
        let down = vec![d1("3000000002", "Бойко", "18000.00", "3960.00")];
        let (out, _) = d1_clarifying(&down, &held);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].text(D1_TYPE), "3");
        assert_eq!(out[0].text("T1RXXXXG17"), "2000");
        assert_eq!(out[0].text("T1RXXXXG20"), "440");
        // A filed КТН 2 adds its sums to the row of the person, so the next «Уточнюючий» repeats
        // nothing.
        let mut base = held.clone();
        apply_filed(
            &mut base,
            d1_clarifying(&up, &held).0,
            MARK_D1,
            DocState::Clarifying,
            true,
        );
        assert_eq!(d1_clarifying(&up, &base).0, Vec::<Row>::new());
    }

    /// «Уточнюючий»: only a requisite (the surname) changed, so there are rows «1» and «0» with the
    /// filed sums.
    #[test]
    fn a_clarifying_d1_corrects_the_requisites_by_marks() {
        let held = vec![d1("3000000002", "Бойко", "20000.00", "4400.00")];
        let current = vec![d1("3000000002", "Бойко-Ткач", "20000.00", "4400.00")];
        let (mut out, both) = d1_clarifying(&current, &held);
        sort(&mut out, MARK_D1, &d1_id, &d1_label);
        assert!(both.is_empty());
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].mark(MARK_D1), Some(RowMark::Exclude));
        assert_eq!(out[0].text("T1RXXXXG111S"), "Бойко");
        assert_eq!(out[1].mark(MARK_D1), Some(RowMark::Enter));
        assert_eq!(out[1].text("T1RXXXXG111S"), "Бойко-Ткач");
        assert_eq!(out[1].text("T1RXXXXG20"), "4400");
        // Both the requisites and the sums changed: the sums wait for the next clarifying
        // calculation («Уточнюючого»).
        let current = vec![d1("3000000002", "Бойко-Ткач", "21000.00", "4620.00")];
        let (out, both) = d1_clarifying(&current, &held);
        assert_eq!(both, vec!["Бойко-Ткач".to_string()]);
        assert!(out.iter().all(|r| r.text("T1RXXXXG20") == "4400"));
    }

    /// 4ДФ, поданий до правила (графа 10 «0» у кожному рядку): податковий орган ввів рядки
    /// вдруге, тож наступний коригуючий виключає повтори.
    #[test]
    fn a_full_4df_corrective_of_before_is_held_twice() {
        let r = row(&[("T1RXXXXG02", "3000000002"), ("T1RXXXXG03A", "20000.00")]);
        let mut base = Vec::new();
        apply_filed(
            &mut base,
            vec![r.clone()],
            MARK_DF,
            DocState::Original,
            false,
        );
        apply_filed(
            &mut base,
            vec![r.clone().with(MARK_DF, "0")],
            MARK_DF,
            DocState::New,
            false,
        );
        assert_eq!(base.len(), 2);
        let out = marked_corrections(std::slice::from_ref(&r), &base, MARK_DF);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].mark(MARK_DF), Some(RowMark::Exclude));
    }
}
