//! «Регістри накопичення»: balances and turnovers of any accumulation register, grouped by up to
//! three of its dimensions, with a drill-down to the movements and the documents (the
//! «Універсальний звіт» of BAS over a register).

use crate::meta::Condition;
use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::{Amount, Id, MomentBound, Period, Qty};
use serde_json::{Value, json};

use super::{
    Column, Drill, Params, Report, ReportResult, ReportRow, RowStyle, month_label, params_object,
    period_params, period_subtitle, std_params,
};
use crate::catalog::uk_sort_key;
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::fields::Fields;
use crate::meta::{FieldMeta, ReportMeta};
use crate::platform::ledger::registers::{
    DimDef, DimFilter, MovementQuery, Periodicity, RegRow, RegisterDef, RegisterKind, ResourceKind,
};

/// «Регістри накопичення (залишки й обороти)».
pub struct RegisterReport;

const MODES: &[(&str, &str)] = &[
    (Mode::BalanceTurnovers.code(), "Залишки й обороти"),
    (Mode::Balances.code(), "Залишки"),
    (Mode::Turnovers.code(), "Обороти"),
    (Mode::Movements.code(), "Рухи"),
];

/// The kind of the report (its parameter `mode`), a closed set: the code is parsed once, and every
/// choice below is an exhaustive `match` (string-code-match).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    BalanceTurnovers,
    Balances,
    Turnovers,
    Movements,
}

impl Mode {
    const fn code(self) -> &'static str {
        match self {
            Mode::BalanceTurnovers => "BALANCE_TURNOVERS",
            Mode::Balances => "BALANCES",
            Mode::Turnovers => "TURNOVERS",
            Mode::Movements => "MOVEMENTS",
        }
    }

    fn parse(code: &str) -> Option<Mode> {
        [
            Mode::BalanceTurnovers,
            Mode::Balances,
            Mode::Turnovers,
            Mode::Movements,
        ]
        .into_iter()
        .find(|m| m.code() == code)
    }

    fn label(self) -> &'static str {
        match self {
            Mode::BalanceTurnovers => "Залишки й обороти",
            Mode::Balances => "Залишки",
            Mode::Turnovers => "Обороти",
            Mode::Movements => "Рухи",
        }
    }

    /// Whether the report shows balances (a register of turnovers has none).
    fn has_balances(self) -> bool {
        match self {
            Mode::BalanceTurnovers | Mode::Balances => true,
            Mode::Turnovers | Mode::Movements => false,
        }
    }
}

/// A summed resource: an amount or a quantity (integer resources are not summed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Res {
    Amount(Amount),
    Qty(Qty),
}

impl Res {
    fn add(&mut self, o: Res) {
        match (self, o) {
            (Res::Amount(a), Res::Amount(b)) => *a += b,
            (Res::Qty(a), Res::Qty(b)) => *a += b,
            _ => {}
        }
    }
    fn neg(self) -> Res {
        match self {
            Res::Amount(a) => Res::Amount(-a),
            Res::Qty(q) => Res::Qty(-q),
        }
    }
    fn is_zero(&self) -> bool {
        match self {
            Res::Amount(a) => a.is_zero(),
            Res::Qty(q) => q.is_zero(),
        }
    }
    fn put(&self, row: ReportRow, key: &str) -> ReportRow {
        match self {
            Res::Amount(a) => row.amount(key, *a),
            Res::Qty(q) => row.qty(key, *q),
        }
    }
    fn put_total(&self, totals: &mut serde_json::Map<String, Value>, key: &str) {
        if self.is_zero() {
            return;
        }
        self.put_total_state(totals, key);
    }
    /// Puts the total of a state column, zero included.
    fn put_total_state(&self, totals: &mut serde_json::Map<String, Value>, key: &str) {
        match self {
            Res::Amount(a) => totals.put(key, *a),
            Res::Qty(q) => totals.put(key, *q),
        }
    }
    fn zero(kind: ResourceKind) -> Res {
        match kind {
            ResourceKind::Qty => Res::Qty(Qty::ZERO),
            // An integer resource is not a column of the report (`columns`).
            ResourceKind::Amount | ResourceKind::Int => Res::Amount(Amount::ZERO),
        }
    }
}

/// The state columns of a report (balances at the bounds, the balances of a balance register)
/// by key, with the kind of their resource: their cells are set at zero too.
type StateKeys = BTreeMap<String, ResourceKind>;

/// Sets the cell `key` of a row from the sums: a flow when not zero, a state always.
fn put_cell(row: ReportRow, sums: &Sums, key: &str, state: &StateKeys) -> ReportRow {
    match (sums.0.get(key), state.get(key)) {
        (Some(Res::Amount(a)), Some(_)) => row.state(key, *a),
        (Some(Res::Qty(q)), Some(_)) => row.state_qty(key, *q),
        (Some(s), None) => s.put(row, key),
        (None, Some(ResourceKind::Qty)) => row.state_qty(key, Qty::ZERO),
        (None, Some(_)) => row.state(key, Amount::ZERO),
        (None, None) => row,
    }
}

fn res_of(row: &RegRow, name: &str, kind: ResourceKind) -> Result<Option<Res>> {
    Ok(match kind {
        ResourceKind::Amount => Some(Res::Amount(row.amount(name)?)),
        ResourceKind::Qty => Some(Res::Qty(row.qty(name)?)),
        ResourceKind::Int => None,
    })
}

/// Values of a row by column key (`qtyOpen`, `amountIn`, …).
#[derive(Debug, Default, Clone)]
struct Sums(BTreeMap<String, Res>);

impl Sums {
    fn add(&mut self, key: String, v: Res) {
        match self.0.get_mut(&key) {
            Some(e) => e.add(v),
            None => {
                self.0.insert(key, v);
            }
        }
    }
    fn merge(&mut self, o: &Sums) {
        for (k, v) in &o.0 {
            self.add(k.clone(), *v);
        }
    }
    fn is_zero(&self) -> bool {
        self.0.values().all(Res::is_zero)
    }
}

#[derive(Debug, Default)]
struct Node {
    sums: Sums,
    children: BTreeMap<Option<String>, Node>,
}

impl Node {
    fn add(&mut self, path: &[Option<String>], sums: &Sums) {
        self.sums.merge(sums);
        if let Some((first, rest)) = path.split_first() {
            self.children
                .entry(first.clone())
                .or_default()
                .add(rest, sums);
        }
    }
}

struct Ctx<'a, 'c> {
    ctx: &'a ReadCtx<'c>,
    def: &'a RegisterDef,
    org: Id,
    from: NaiveDate,
    to: NaiveDate,
    mode: Mode,
    groups: Vec<&'a DimDef>,
    values: Vec<(String, String)>,
    names: crate::catalog::Names<'a>,
    titles: BTreeMap<Id, String>,
    state: StateKeys,
}

impl Ctx<'_, '_> {
    fn dim_text(&mut self, dim: &DimDef, value: Option<&str>) -> Result<String> {
        let Some(v) = value.filter(|v| !v.is_empty()) else {
            return Ok(crate::catalog::NOT_SPECIFIED.to_string());
        };
        Ok(match dim.ref_type.as_deref() {
            Some("document") => match Id::parse(v) {
                Ok(id) => {
                    if let Some(t) = self.titles.get(&id) {
                        t.clone()
                    } else {
                        let t = self
                            .ctx
                            .document_title(&id)?
                            .unwrap_or_else(|| v.to_string());
                        self.titles.insert(id, t.clone());
                        t
                    }
                }
                Err(_) => v.to_string(),
            },
            Some(_) => self.names.get(v),
            None => dim.value_label(v).to_string(),
        })
    }

    /// Name of a dimension value without the cache (drill parameters).
    fn value_name(&self, dim: &DimDef, v: &str) -> String {
        match (dim.ref_type.as_deref(), Id::parse(v)) {
            (Some("document"), Ok(id)) => self
                .titles
                .get(&id)
                .cloned()
                // saturate: a recorder without a title (gone, or a failed read of it) shows its id
                .or_else(|| self.ctx.document_title(&id).ok().flatten())
                .unwrap_or_else(|| v.to_string()),
            (Some(_), _) => self.names.get(v),
            (None, _) => v.to_string(),
        }
    }

    fn filter(&self, path: &[(String, Option<String>)]) -> DimFilter {
        let mut f = DimFilter::new();
        for (d, v) in &self.values {
            f = f.eq(d, v);
        }
        for (d, v) in path {
            if let Some(v) = v {
                f = f.eq(d, v);
            }
        }
        f
    }

    /// Params of a drill: the register, the groups and the values of the row path.
    fn drill_params(
        &self,
        path: &[(String, Option<String>)],
        mode: Mode,
        extra_group: Option<&str>,
        range: (NaiveDate, NaiveDate),
    ) -> Drill {
        let mut extra = json!({"register": self.def.code, "mode": mode.code()});
        let mut n = 0;
        let mut pairs: Vec<(String, Option<String>)> = self
            .values
            .iter()
            .filter(|(d, _)| !path.iter().any(|(p, _)| p == d))
            .map(|(d, v)| (d.clone(), Some(v.clone())))
            .collect();
        pairs.extend(path.iter().cloned());
        for (d, v) in &pairs {
            n += 1;
            extra[format!("group{n}")] = json!(d);
            if let Some(v) = v {
                extra[format!("value{n}")] = json!(v);
                // The name of the value, for the filter chip and the printed header (`<param>$`).
                if let Some(dim) = self.def.dims.iter().find(|x| &x.name == d) {
                    extra[format!("value{n}$")] = json!(self.value_name(dim, v));
                }
            }
        }
        if let Some(g) = extra_group
            && n < 3
        {
            extra[format!("group{}", n + 1)] = json!(g);
        }
        Drill::report(
            "register_report",
            std_params(&self.org, range.0, range.1, extra),
        )
    }

    /// The summed resources: the amounts in a currency first («Сума у валюті → Сума, грн»),
    /// otherwise in the order of the register.
    fn summable(&self) -> Vec<(&str, &str, ResourceKind)> {
        let mut res: Vec<&crate::platform::ledger::registers::ResourceDef> = self
            .def
            .resources
            .iter()
            .filter(|r| r.kind != ResourceKind::Int)
            .collect();
        res.sort_by_key(|r| r.currency_of.is_none());
        res.into_iter()
            .map(|r| (r.name.as_str(), r.label.as_str(), r.kind))
            .collect()
    }

    fn group_names(&self) -> Vec<&str> {
        self.groups.iter().map(|d| d.name.as_str()).collect()
    }

    fn path_of(&self, row: &RegRow) -> Vec<Option<String>> {
        self.groups
            .iter()
            .map(|d| row.dim(&d.name).map(str::to_string))
            .collect()
    }

    /// Group rows for one period range.
    fn tree(&self, from: NaiveDate, to: NaiveDate) -> Result<Node> {
        let f = self.filter(&[]);
        let groups = self.group_names();
        let res = self.summable();
        let mut root = Node::default();
        let balance_rows = |at: MomentBound, suffix: &str, root: &mut Node| -> Result<()> {
            for r in self
                .ctx
                .balance(&self.def.code, &self.org, at, &f, &groups)?
            {
                let mut s = Sums::default();
                for (name, _, kind) in &res {
                    if let Some(v) = res_of(&r, name, *kind)? {
                        s.add(format!("{name}{suffix}"), v);
                    }
                }
                root.add(&self.path_of(&r), &s);
            }
            Ok(())
        };
        match self.mode {
            Mode::Balances => balance_rows(MomentBound::end_of_day(to), "", &mut root)?,
            Mode::BalanceTurnovers | Mode::Turnovers => {
                if self.mode == Mode::BalanceTurnovers {
                    balance_rows(MomentBound::start_of_day(from), "Open", &mut root)?;
                    balance_rows(MomentBound::end_of_day(to), "Close", &mut root)?;
                }
                let turnover_kind = self.def.kind == RegisterKind::Turnover;
                for r in self.ctx.turnovers(
                    &self.def.code,
                    &self.org,
                    from,
                    to,
                    &f,
                    &groups,
                    Periodicity::None,
                )? {
                    let mut s = Sums::default();
                    for (name, _, kind) in &res {
                        let (Some(i), Some(o)) = (
                            res_of(&r.receipt, name, *kind)?,
                            res_of(&r.expense, name, *kind)?,
                        ) else {
                            continue;
                        };
                        s.add(format!("{name}In"), i);
                        s.add(format!("{name}Out"), o);
                        if turnover_kind {
                            let mut net = i;
                            net.add(o.neg());
                            s.add(name.to_string(), net);
                        }
                    }
                    let path: Vec<Option<String>> = self
                        .groups
                        .iter()
                        .map(|d| r.dim(&d.name).map(str::to_string))
                        .collect();
                    root.add(&path, &s);
                }
            }
            Mode::Movements => {}
        }
        Ok(root)
    }

    fn rows(
        &mut self,
        node: &Node,
        depth: usize,
        path: &mut Vec<(String, Option<String>)>,
        keys: &[String],
        range: (NaiveDate, NaiveDate),
    ) -> Result<Vec<ReportRow>> {
        let Some(dim) = self.groups.get(depth).copied() else {
            return Ok(Vec::new());
        };
        // The grouping level is less than the number of dimensions of a register.
        let level = u32::try_from(depth)
            .map_err(|_| Error::internal(format!("рівень групування {depth}")))?;
        let mut sorted: Vec<(String, &Option<String>, &Node)> = Vec::new();
        for (v, ch) in &node.children {
            let text = self.dim_text(dim, v.as_deref())?;
            let key = match v {
                None => "\u{10FFFF}".to_string(),
                Some(_) => uk_sort_key(&text),
            };
            sorted.push((key, v, ch));
        }
        sorted.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
        let mut out = Vec::new();
        for (_, v, ch) in sorted {
            if ch.sums.is_zero() && ch.children.values().all(|c| c.sums.is_zero()) {
                continue;
            }
            let text = self.dim_text(dim, v.as_deref())?;
            path.push((dim.name.clone(), v.clone()));
            let mut row = ReportRow::new(level).cell("row", &text);
            if let Some(v) = v {
                row = row.cell("value", v);
            }
            for k in keys {
                row = put_cell(row, &ch.sums, k, &self.state);
            }
            let movements = self.drill_params(path, Mode::Movements, None, range);
            row = row.drill_cells(
                &keys.iter().map(String::as_str).collect::<Vec<_>>(),
                &movements,
            );
            let last = depth + 1 == self.groups.len();
            let next_dim = self
                .def
                .dims
                .iter()
                .find(|d| {
                    !self.values.iter().any(|(n, _)| n == &d.name)
                        && !path.iter().any(|(n, _)| n == &d.name)
                })
                .map(|d| d.name.clone());
            let name_drill = match (last, next_dim) {
                (true, Some(next)) if path.len() + self.values.len() < 3 => {
                    self.drill_params(path, self.mode, Some(&next), range)
                }
                _ => movements,
            };
            row = row.drill("row", name_drill);
            let children = self.rows(ch, depth + 1, path, keys, range)?;
            if !children.is_empty() {
                row = row.style(RowStyle::Group);
                row.children = children;
            }
            path.pop();
            out.push(row);
        }
        Ok(out)
    }
}

fn dims_list(def: &RegisterDef) -> String {
    def.dims
        .iter()
        .map(|d| d.label.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

impl Report for RegisterReport {
    fn meta(&self) -> ReportMeta {
        let mut meta = ReportMeta::of("register_report", "Регістри накопичення")
            .params(period_params())
            .param(FieldMeta::register("register", "Регістр").required())
            .param(
                FieldMeta::enumeration("mode", "Вид", MODES)
                    .hint("Порожньо — залишки й обороти (для регістру оборотів — обороти)"),
            );
        for n in 1..=3 {
            meta = meta.param(FieldMeta::register_dim(
                &format!("group{n}"),
                &format!("Групування {n}"),
                "register",
            ));
        }
        for n in 1..=3 {
            meta = meta
                .param(FieldMeta::string(&format!("value{n}"), &format!("Значення {n}")).hidden());
        }
        meta.param(
            FieldMeta::enumeration(
                "periodicity",
                "Періодичність",
                &[
                    ("NONE", "Без періодів"),
                    ("DAY", "За днями"),
                    ("MONTH", "За місяцями"),
                ],
            )
            .default_value(json!("NONE"))
            .visible_when(Condition::field_in(
                "mode",
                &[Mode::Turnovers.code(), Mode::BalanceTurnovers.code()],
            )),
        )
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = params_object(params)?;
        let pr = Params(&p);
        let org = pr.org()?;
        let (from, to) = pr.range()?;
        let code = p.req_str("register", "Регістр")?;
        let def = ctx
            .app()
            .register_defs()
            .find(|d| d.code == code)
            .ok_or_else(|| Error::field("register", format!("Невідомий регістр «{code}»")))?
            .clone();
        let mode = match p.opt_text_of("mode", "Вид")? {
            Some(m) => Mode::parse(&m)
                .ok_or_else(|| Error::field("mode", format!("Невідомий вид звіту «{m}»")))?,
            None if def.kind == RegisterKind::Turnover => Mode::Turnovers,
            None => Mode::BalanceTurnovers,
        };
        if def.kind == RegisterKind::Turnover && mode.has_balances() {
            return Err(Error::field(
                "mode",
                format!(
                    "Регістр «{}» — регістр оборотів, у нього немає залишків: оберіть «Обороти» або «Рухи»",
                    def.label
                ),
            ));
        }
        let periodicity = match p.opt_text_of("periodicity", "Періодичність")?.as_deref()
        {
            None | Some("NONE") => Periodicity::None,
            Some("DAY") => Periodicity::Day,
            Some("MONTH") => Periodicity::Month,
            Some(other) => {
                return Err(Error::field(
                    "periodicity",
                    format!("Невідома періодичність «{other}»"),
                ));
            }
        };
        // The groups and the values of the filter: every dimension must belong to the register.
        let mut errors = Vec::new();
        let mut groups: Vec<&DimDef> = Vec::new();
        let mut values: Vec<(String, String)> = Vec::new();
        let mut path_values: Vec<(usize, String)> = Vec::new();
        for n in 1..=3 {
            let key = format!("group{n}");
            let Some(name) = p.opt_text_of(&key, &format!("Групування {n}"))? else {
                continue;
            };
            match def.dims.iter().find(|d| d.name == name) {
                None => errors.push(crate::error::FieldError::new(
                    &key,
                    format!(
                        "Регістр «{}» не має виміру «{name}». Допустимі виміри: {}",
                        def.label,
                        dims_list(&def)
                    ),
                )),
                Some(d) if groups.iter().any(|g| g.name == d.name) => {
                    errors.push(crate::error::FieldError::new(
                        &key,
                        format!("Вимір «{}» уже вибрано в іншому групуванні", d.label),
                    ))
                }
                Some(d) => {
                    if let Some(v) =
                        p.opt_text_of(&format!("value{n}"), &format!("Значення групування {n}"))?
                    {
                        path_values.push((groups.len(), v));
                    }
                    groups.push(d);
                }
            }
        }
        if !errors.is_empty() {
            return Err(Error::Validation { messages: errors });
        }
        if groups.is_empty()
            && mode != Mode::Movements
            && let Some(first) = def.dims.first()
        {
            groups.push(first);
        }
        // A group with a value acts as a filter; the grouping continues below it.
        let mut kept: Vec<&DimDef> = Vec::new();
        for (i, g) in groups.iter().enumerate() {
            match path_values.iter().find(|(gi, _)| *gi == i) {
                Some((_, v)) => values.push((g.name.clone(), v.clone())),
                None => kept.push(g),
            }
        }
        if kept.is_empty() && mode != Mode::Movements {
            // Filtered by every group: show the next dimension (or the filtered value itself).
            match def
                .dims
                .iter()
                .find(|d| !values.iter().any(|(n, _)| n == &d.name))
            {
                Some(next) => kept.push(next),
                None => {
                    if let Some(last) = groups.last() {
                        values.retain(|(n, _)| n != &last.name);
                        kept.push(last);
                    }
                }
            }
        }
        let names = ctx.names();
        let mut c = Ctx {
            ctx,
            def: &def,
            org,
            from,
            to,
            mode,
            groups: kept,
            values,
            names,
            titles: BTreeMap::new(),
            state: StateKeys::new(),
        };
        let mut subtitle = vec![format!(
            "{}, {}",
            ctx.repr(&org.to_string())?,
            period_subtitle(from, to)
        )];
        subtitle.push(mode.label().to_string());
        for (d, v) in c.values.clone() {
            if let Some(dim) = def.dims.iter().find(|x| x.name == d) {
                let text = c.dim_text(dim, Some(&v))?;
                subtitle.push(format!("{}: {text}", dim.label));
            }
        }
        // The title names only the register and the mode; the values of a drill-down are in the
        // subtitle («Склад: Основний склад»). The client builds a breadcrumb from the title and the
        // hidden filters `valueN$` («Регістр «Товари на складах»: Основний склад, Кава»), so values
        // in the title would be printed twice («…: Основний склад: Основний склад»).
        let title = if mode == Mode::Movements {
            format!("Рухи регістру «{}»", def.label)
        } else {
            format!("Регістр «{}»", def.label)
        };
        if mode == Mode::Movements {
            return movements(&mut c, title, subtitle.join("; "));
        }
        let res = c.summable();
        let mut columns = vec![Column::new(
            "row",
            &c.groups
                .iter()
                .map(|d| d.label.as_str())
                .collect::<Vec<_>>()
                .join(" / "),
            "string",
        )];
        if periodicity != Periodicity::None {
            columns[0].label = format!("Період / {}", columns[0].label);
        }
        let col_type = |k: ResourceKind| {
            if k == ResourceKind::Qty {
                "qty"
            } else {
                "amount"
            }
        };
        let mut keys: Vec<String> = Vec::new();
        let mut state_keys: Vec<(String, ResourceKind)> = Vec::new();
        let turnover_kind = def.kind == RegisterKind::Turnover;
        for (name, label, kind) in &res {
            let t = col_type(*kind);
            let cols: Vec<(String, &str)> = match mode {
                Mode::BalanceTurnovers => vec![
                    (format!("{name}Open"), "На початок"),
                    (format!("{name}In"), "Надходження"),
                    (format!("{name}Out"), "Вибуття"),
                    (format!("{name}Close"), "На кінець"),
                ],
                Mode::Balances => vec![(name.to_string(), *label)],
                Mode::Turnovers | Mode::Movements if turnover_kind => vec![
                    (name.to_string(), "Оборот"),
                    (format!("{name}In"), "Надходження"),
                    (format!("{name}Out"), "Вибуття"),
                ],
                Mode::Turnovers | Mode::Movements => vec![
                    (format!("{name}In"), "Надходження"),
                    (format!("{name}Out"), "Вибуття"),
                ],
            };
            for (k, l) in cols {
                let mut col = Column::new(&k, l, t);
                if mode != Mode::Balances {
                    col = col.group(*label);
                }
                // The balances at the bounds and the balances of a balance register are states.
                let state = match mode {
                    Mode::BalanceTurnovers => k.ends_with("Open") || k.ends_with("Close"),
                    Mode::Balances => !turnover_kind,
                    Mode::Turnovers | Mode::Movements => false,
                };
                if state {
                    col = col.state();
                    state_keys.push((k.clone(), *kind));
                }
                keys.push(k);
                columns.push(col);
            }
        }
        c.state.extend(state_keys);
        let mut result = ReportResult::new(title, subtitle.join("; "), columns);
        let mut total = Sums::default();
        if periodicity == Periodicity::None {
            let root = c.tree(from, to)?;
            total = root.sums.clone();
            result.rows = c.rows(&root, 0, &mut Vec::new(), &keys, (from, to))?;
        } else {
            // A «Період» level above the groups, with balances at the bounds of every period.
            let mut d = match periodicity {
                Periodicity::Month => Period::of(from).first_day(),
                // `None` takes the other branch above
                Periodicity::Day | Periodicity::None => from,
            };
            let mut first = true;
            while d <= to {
                let (start, end, next, label) = match periodicity {
                    Periodicity::Month => {
                        let p = Period::of(d);
                        (
                            p.first_day().max(from),
                            p.last_day().min(to),
                            p.next().first_day(),
                            month_label(d),
                        )
                    }
                    // `None` takes the other branch above
                    Periodicity::Day | Periodicity::None => {
                        (d, d, kernel::dates::next_day(d), kernel::format_date_ua(d))
                    }
                };
                let root = c.tree(start, end)?;
                for (k, v) in &root.sums.0 {
                    // Balances of the range: the opening of the first period, the closing of the
                    // last.
                    let keep = match k {
                        k if k.ends_with("Open") => first,
                        k if k.ends_with("Close") => next > to,
                        _ => true,
                    };
                    if keep {
                        total.add(k.clone(), *v);
                    }
                }
                if !root.sums.is_zero() {
                    let mut row = ReportRow::new(0)
                        .style(RowStyle::Group)
                        .cell("row", &label)
                        .cell("period", start);
                    for k in &keys {
                        row = put_cell(row, &root.sums, k, &c.state);
                    }
                    let mut children = c.rows(&root, 0, &mut Vec::new(), &keys, (start, end))?;
                    for ch in &mut children {
                        shift(ch, 1);
                    }
                    row.children = children;
                    result.rows.push(row);
                }
                first = false;
                if next <= d {
                    break;
                }
                d = next;
            }
        }
        for k in &keys {
            match (total.0.get(k), c.state.get(k)) {
                (Some(v), Some(_)) => v.put_total_state(&mut result.totals, k),
                (Some(v), None) => v.put_total(&mut result.totals, k),
                (None, Some(kind)) => Res::zero(*kind).put_total_state(&mut result.totals, k),
                (None, None) => {}
            }
        }
        Ok(result)
    }
}

fn shift(row: &mut ReportRow, by: u32) {
    row.level += by;
    for ch in &mut row.children {
        shift(ch, by);
    }
}

impl crate::App {
    /// The «Джерело» of a movement: written by the document itself (`primary`), computed by a
    /// calculator of a module and named by the calculator ([`crate::Calculator::label`]), or
    /// written by a step of the month closing and named by the step
    /// ([`crate::ClosingStep::label`], «Нарахування амортизації»); a source without a name is
    /// shown with its code.
    pub fn movement_source_label(&self, source: &str) -> String {
        if source == "primary" {
            return "Документ".to_string();
        }
        self.calculators()
            .iter()
            .find(|c| c.code() == source)
            .and_then(|c| c.label().map(str::to_string))
            .or_else(|| {
                self.closing_steps()
                    .iter()
                    .find(|s| s.code() == source)
                    .map(|s| s.label().to_string())
            })
            .unwrap_or_else(|| format!("Розрахунок «{source}»"))
    }

    /// The «Джерело» of an entry or a movement in the panels of a document (`sourceLabel` of
    /// `doc.movements.get`): [`crate::App::movement_source_label`]; an empty source means the
    /// document itself wrote the entry or the movement.
    pub fn document_source_label(&self, source: &str) -> String {
        if source.is_empty() {
            return self.movement_source_label("primary");
        }
        self.movement_source_label(source)
    }
}

/// `mode = movements`: a row per movement, the resources signed (receipt «+», expense «−»).
fn movements(c: &mut Ctx<'_, '_>, title: String, subtitle: String) -> Result<ReportResult> {
    let def = c.def;
    let mut columns = vec![
        Column::new("date", "Дата", "date"),
        Column::new("document", "Документ", "string"),
        Column::new("lineNo", "№", "int"),
        Column::new("source", "Джерело", "string"),
    ];
    for d in &def.dims {
        columns.push(Column::new(&format!("d_{}", d.name), &d.label, "string"));
    }
    for r in &def.resources {
        let t = match r.kind {
            ResourceKind::Amount => "amount",
            ResourceKind::Qty => "qty",
            ResourceKind::Int => "int",
        };
        let mut col = Column::new(&r.name, &r.label, t);
        // An amount in the currency of a code dimension follows that column and is blank for the
        // hryvnia (`ReportResult::arrange`).
        if let Some(dim) = &r.currency_of
            && def
                .dims
                .iter()
                .any(|d| &d.name == dim && d.ref_type.is_none())
        {
            col = col.currency_of(format!("d_{dim}"));
        }
        columns.push(col);
    }
    let mut result = ReportResult::new(title, subtitle, columns);
    let q = MovementQuery::new(&def.code, c.org)
        .filter(c.filter(&[]))
        .after(MomentBound::start_of_day(c.from))
        .through(MomentBound::end_of_day(c.to));
    let list = c.ctx.movements(&q)?;
    let mut totals: BTreeMap<String, Res> = BTreeMap::new();
    for m in &list {
        let title = c.dim_text(
            &DimDef::new("", "", Some("document")),
            Some(&m.recorder_id.to_string()),
        )?;
        let mut row = ReportRow::new(0)
            .cell("date", m.moment.date)
            .cell("document", title)
            .cell("lineNo", m.line_no)
            .cell("source", c.ctx.app().movement_source_label(&m.source))
            .cell("recorder", m.recorder_id);
        for d in &def.dims {
            let text = match m.row.dim(&d.name) {
                Some(v) => c.dim_text(d, Some(v))?,
                None => String::new(),
            };
            row = row.cell(&format!("d_{}", d.name), text);
        }
        for r in &def.resources {
            match res_of(&m.row, &r.name, r.kind)? {
                Some(v) => {
                    let v = if m.sign < 0 { v.neg() } else { v };
                    row = v.put(row, &r.name);
                    match totals.get_mut(&r.name) {
                        Some(t) => t.add(v),
                        None => {
                            totals.insert(r.name.clone(), v);
                        }
                    }
                }
                None => {
                    let i = m.row.int(&r.name)?;
                    if i != 0 {
                        row = row.cell(&r.name, i);
                    }
                }
            }
        }
        let drill = Drill::document(m.recorder_id);
        row = row.drill_row("document", &["date"], &drill);
        result.rows.push(row);
    }
    for (k, v) in totals {
        v.put_total(&mut result.totals, &k);
    }
    result.totals.put("count", list.len());
    Ok(result)
}
