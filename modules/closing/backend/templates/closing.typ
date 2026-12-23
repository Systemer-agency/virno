// Shared blocks of the closing module forms: `#import "/closing.typ": *` (after "/lib.typ").
// Data: mod_closing::forms (statement_header, head_signatures).
#import "/lib.typ": *

/// A bordered cell of the codes block («КОДИ»).
#let code-cell(body, colspan: 1) = table.cell(
  colspan: colspan,
  stroke: rule-stroke,
  align: center + horizon,
  box(body),
)

/// «Підприємство ________»: a label and its value on an underline filling the line. A long
/// label gets `label-width` and wraps, so that the value keeps the room of one line.
#let filled(label, value, width: 1fr, label-width: auto) = grid(
  columns: (label-width, width),
  column-gutter: 2mm,
  align: bottom,
  label,
  block(width: 100%, stroke: (bottom: 0.5pt), inset: (bottom: 1.5pt, x: 1pt), value),
)

/// The header of the financial statements of НП(С)БО 25 (додатки 1 і 2): the reference to the
/// standard, the codes block with the date, the enterprise and its codes by ЄДРПОУ, КАТОТТГ,
/// КОПФГ and КВЕД, the average number of employees, the address and phone, the unit of measure.
#let statement-header(h) = {
  form-ref(h.appendix)
  v(4pt)
  set text(size: 8.5pt)
  table(
    columns: (1fr, auto, 17mm, 9mm, 9mm),
    stroke: none,
    inset: (x: 2pt, y: 2.6pt),
    align: (x, y) => if x == 1 { right + bottom } else { left + bottom },
    // the labels of the date and of the codes block span the first two columns, so the second
    // column is only as wide as «за КАТОТТГ» and the names get the rest of the line
    table.cell(colspan: 2, []), code-cell(colspan: 3, strong[КОДИ]),
    table.cell(colspan: 2, align: right + bottom, [Дата (рік, місяць, число)]),
    code-cell(h.date.at(0)), code-cell(h.date.at(1)), code-cell(h.date.at(2)),
    // form-text: the block «КОДИ» of the blank (НП(С)БО 1, додаток 1): the enterprise «за ЄДРПОУ» by the form itself
    filled("Підприємство", h.enterprise), [за ЄДРПОУ], code-cell(colspan: 3, h.edrpou),
    filled("Територія", h.territory), [за КАТОТТГ], code-cell(colspan: 3, text(size: 7pt, h.katottg)),
    filled("Організаційно-правова форма господарювання", h.legalForm, label-width: 44mm), [за КОПФГ], code-cell(colspan: 3, h.kopfg),
    filled("Вид економічної діяльності", h.activity), [за КВЕД], code-cell(colspan: 3, h.kved),
    table.cell(colspan: 5, filled("Середня кількість працівників", h.employees, width: 30mm)),
    table.cell(colspan: 5, filled("Адреса, телефон", h.address)),
    table.cell(colspan: 5, [Одиниця виміру: #h.unit]),
  )
}

/// The title of a form of the statements: «Фінансова звітність малого підприємства», «1. Баланс»,
/// «на 31 березня 2026 р.» and, on the right, «Форма № 1-м | Код за ДКУД | 1801006».
#let statement-title(set-title, title, period, form-code, dkud) = {
  align(center, block(above: 8pt, below: 2pt, {
    text(weight: "bold", size: 10pt, set-title)
    linebreak()
    v(2pt)
    text(weight: "bold", size: 12pt, title)
    linebreak()
    text(size: 10pt, period)
  }))
  align(right, block(below: 4pt, table(
    columns: (auto, auto, 24mm),
    stroke: none,
    inset: (x: 3pt, y: 2.6pt),
    align: horizon,
    [Форма № #form-code], [Код за ДКУД], code-cell(dkud),
  )))
}

/// Signatures of the statements and declarations: «Керівник ____ (підпис) ____ (Власне ім'я
/// ПРІЗВИЩЕ)». `items` — array of `(role, name)` dictionaries.
#let head-signatures(items) = block(above: 14pt, breakable: false, grid(
  columns: (52mm, 34mm, 6mm, 1fr),
  row-gutter: (2pt, 12pt) * items.len(),
  align: (x, y) => if x == 0 { left + bottom } else { center + bottom },
  ..items.map(s => (
    text(weight: "bold", s.role),
    block(width: 100%, stroke: (bottom: 0.5pt), inset: (bottom: 1.5pt), box(height: 1.2em)),
    [],
    block(width: 100%, stroke: (bottom: 0.5pt), inset: (bottom: 1.5pt), s.name),
    [],
    sig-caption("(підпис)"),
    [],
    sig-caption("(Власне ім'я ПРІЗВИЩЕ)"),
  )).flatten(),
))

/// A framed remark at the top of a demo declaration.
#let demo-banner(t) = block(
  width: 100%,
  inset: 5pt,
  stroke: 0.6pt + caption-fill,
  fill: luma(245),
  below: 8pt,
  text(size: small-size + 1pt, t),
)

/// The header fields of a declaration: a two-column table «показник | значення».
#let declaration-head(rows) = block(below: 8pt, table(
  columns: (62mm, 1fr),
  stroke: rule-stroke,
  inset: (x: 4pt, y: 3pt),
  fill: (x, y) => if x == 0 { header-fill } else { none },
  ..rows.map(r => (text(size: 8pt, r.at(0)), text(size: 8.5pt, weight: "bold", r.at(1)))).flatten(),
))

/// Reference figures of a declaration: a bordered table «показник | сума».
#let reference-table(rows) = block(below: 6pt, table(
  columns: (1fr, 32mm),
  stroke: rule-stroke,
  inset: (x: 4pt, y: 3pt),
  align: (x, y) => if x == 1 { right + horizon } else { left + horizon },
  ..rows.map(r => (text(size: 8pt, r.at(0)), box(text(size: 8pt, r.at(1))))).flatten(),
))
