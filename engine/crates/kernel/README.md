# kernel — типи-значення рушія

The value types every crate of the engine shares: money, quantities, prices, rates, identifiers,
periods and dates, the requisites and the codes, the traces of calculations. No I/O (the crate
doc, `src/lib.rs`, lists the types).

## Dates without a panic

A date of the books is made by a total operation: no `from_ymd_opt(…).expect(…)`, no
`succ_opt().expect(…)`. The module is
`kernel::dates` (`src/dates.rs`).

| Need | Write | Not |
|---|---|---|
| a constant date | `kernel::date!(2026, 1, 31)` — checked by the compiler: `date!(2026, 2, 30)` and parts that are not constants do not compile | `NaiveDate::from_ymd_opt(2026, 1, 31).expect("valid date")` |
| the first / the last day of the month of a date | `dates::first_day_of_month(d)`, `dates::last_day_of_month(d)` | `from_ymd_opt(d.year(), d.month(), 1).expect(…)`, `…pred_opt().expect(…)` |
| of the quarter | `dates::first_day_of_quarter(d)`, `dates::last_day_of_quarter(d)` | `from_ymd_opt(y, q * 3 + 1, 1)…pred_opt()` |
| of the year | `dates::first_day_of_year(d)`, `dates::last_day_of_year(d)` | `from_ymd_opt(d.year(), 12, 31).expect(…)` |
| of a year given as a number | `Year::new(y)?` (a `ValueError` with the text for the field), then `.first_day()` / `.last_day()` | `from_ymd_opt(year, 1, 1).expect(…)` |
| of a month given as a period | `Period::first_day()`, `last_day()`, `days()`; `Period::of(d)`, `Period::from_parts(Year, Month)` | `from_ymd_opt(p.year(), p.month(), 1).expect(…)` |
| a day of a month (a payday, «до 20 числа») | `const DAY: DayOfMonth = DayOfMonth::of(20);` (out of 1–31 it does not compile), then `DAY.in_month(period)` — cut to the end of a shorter month | `from_ymd_opt(y, m, 20).expect(…)` |
| the next / the previous day | `dates::next_day(d)`, `dates::prev_day(d)` | `d.succ_opt().expect(…)` |
| days and months forward or back | `dates::add_days(d, n: i64)`, `dates::add_months(d, n: i32)` — the day cut to the end of a shorter month (31.01 + 1 = 28.02) | `checked_add_days(…).expect(…)`, `checked_add_months(…).expect(…)` |
| a loop over the days of a range | `for d in dates::days_through(from, to)` (inclusive; none when `to < from`) | `while d <= to { …; d = d.succ_opt().expect(…) }` |
| the number of days of a range | `Days::between(from, to)` (inclusive, zero when `to < from`) | `(to - from).num_days() as u32 + 1` |
| a constant month (the first / the last period of a form, an edition of a blank) | `kernel::period!(2025, 3)` — a `const`, `period!(2025, 13)` does not compile | `Period::new(2025, 3).ok()` (an impossible month silently becomes «no bound») |

The steps saturate at `Date::MIN` / `Date::MAX` (chrono's range, ±262 000 years) instead of
failing: from a date the engine accepts (`MIN_YEAR..=MAX_YEAR`, `parse_date`) no calculation of
the books reaches them. `Period::next`, `prev` and `add_months` saturate the same way, so
`Period::first_day` / `last_day` exist for every period.

## Other total helpers

- `Iban::mfo()` — the МФО of a parsed Ukrainian IBAN, read by bytes; `requisites::iban_bank_code(&str)`
  for a text that has not passed the check (a wrong check digit still names the bank) — `None`,
  never a panic, for a letter in place of a digit.
- `words::counted(n, forms)` / `plural` take any integer (`usize`, `i64`, `u8` …: the trait
  `words::Count`), so a count needs no `as u64`; a negative number agrees by its absolute value.
- `Month::index0()`, `Month::quarter_start()`, `Month::{JANUARY, MARCH, JUNE, SEPTEMBER, DECEMBER}`.

## Counts without `as`

`kernel::count`: `len_i64` / `len_u64` (the length of a collection for SQL and JSON),
`page_bound` (a `limit` / `offset` as an index), `line_no` / `row_index` (the line from 1 of a row
of a table and back), and the trait `Tally` — the count of an iterator in its own type (`tally()`
— `i64`, `days()` / `working_days()`, `day_count()` — `u32`). Not
`i64::try_from(v.len()).unwrap_or(i64::MAX)` copied in every crate.

## The numbers of the staff and days with a fraction

`StaffUnits` (the units of a position of the staffing table, step 0,25), `AvgHeadcount` (the
average number of staff of a month, Інструкція № 286: `of(person_days, days)`, `whole()` — to the
even digit) and `FractionalDays` (calendar days with a fraction: the vacation rights, the
compensation) — not a `Decimal` that can be added to a quantity of goods or to whole `Days`.

## `#[must_use]`

The value types are `#[must_use]` (`Amount`, `Qty`, `Price`, `Rate`, `CurAmount`, `FxRate`,
`Valued`, `NetAmount`, `GrossAmount`, `VatSplit`, `Percent`, `Exact`, `Share`, `Days`, `Hours`,
`Months`, `Period`, `Year`, `Month`, `TaxPeriod`, `Moment`, the codes, `Address`, `PersonName` …),
and so are the pure methods: a result computed and dropped is a warning, an error of the gate
(`-D warnings`). `Id` is not `#[must_use]` as a type — it is the handle a creation returns, and a
caller that creates for the effect drops it rightly; `Id::new`, `parse` and the readers are.

A result dropped on purpose is written as `#[expect(unused_must_use, reason = "…")]` on the
statement, never `let _ =`.

## The static guarantees of step 0

Value types that make a class of defects impossible to write.
Each has a private constructor or no conversion to its neighbour, a `compile_fail`
doctest of what does not compile, and costs nothing over its primitive (`#[repr(transparent)]`,
`tests/layout.rs`).

| Type | What it closes | Consumer |
|---|---|---|
| `Entered<T>` | an empty field taken for a typed 0 (`null` ≠ `"0"` on the wire) | the setup of an organization, the wizard, «Введення залишків» |
| `Sourced<T>` + `PriorYearSource` | a figure of the previous year without a source (silently 0) | the reports, `PriorYear` port |
| `Timeline<T>` → `OnDate<T>` | a dated fact read «now» instead of on the date of the operation; `OnDate` is made only by `Timeline::on` | the reads on a date |
| `SumOfRounded<T>` | a total rounded on its own instead of the sum of its rounded lines | the reports |
| `Thousands` + `thousands::round` (algorithm R) | a presented value rounded out of the apportionment; a computed one is made only by algorithm R (`Rounded::presented`), a filed one by `Thousands::as_filed` | `mod-statements` |
| `WithheldTax` / `TransferredTax` | a withheld tax counted as paid | payroll |
| `TaxCost` / `BookCost` | the tax and the book value of an asset swapped or added | fixed assets |
| `ContractPrice` + `PriceSide` | a price of 0,00 (a free operation has a type of its own) and the VAT inside an amount where a net one is taken | trade, finance |

Algorithm R moved here from `mod-statements/src/domain/round.rs` (that file re-exports it), so
there is one rule of a presented value for every form.
