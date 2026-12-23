// Shared blocks of the financial statement forms: `#import "/statements.typ": *` (after
// "/lib.typ"). Data: mod_closing::statements::forms (header, signatures).
// Sources: НП(С)БО 1 «Загальні вимоги до фінансової звітності» (наказ Мінфіну від 07.02.2013
// № 73), додаток 1 (шапка форм № 1–4); НП(С)БО 25 «Спрощена фінансова звітність» (наказ Мінфіну
// від 25.02.2000 № 39), додатки 1 і 2 (шапка форм № 1-м, 2-м, 1-мс, 2-мс).
#import "/lib.typ": *

/// A bordered cell of the codes block («КОДИ»).
#let fs-code-cell(body, colspan: 1) = table.cell(
  colspan: colspan,
  stroke: rule-stroke,
  align: center + horizon,
  box(body),
)

/// «Підприємство ________»: a label and its value on an underline filling the line.
#let fs-filled(label, value, width: 1fr, label-width: auto) = grid(
  columns: (label-width, width),
  column-gutter: 2mm,
  align: bottom,
  label,
  block(width: 100%, stroke: (bottom: 0.5pt), inset: (bottom: 1.5pt, x: 1pt), value),
)

/// The header of a form: the reference to the approved form, the codes block with the date,
/// the enterprise and its codes, the average number of employees (balance sheet), the address,
/// the unit of measure and, for form № 1, «Складено: за положеннями (стандартами)
/// бухгалтерського обліку [v] / за міжнародними стандартами фінансової звітності [ ]».
#let fs-header(h) = {
  form-ref(h.appendix)
  v(4pt)
  set text(size: 8.5pt)
  table(
    columns: (1fr, auto, 17mm, 9mm, 9mm),
    stroke: none,
    inset: (x: 2pt, y: 2.6pt),
    align: (x, y) => if x == 1 { right + bottom } else { left + bottom },
    table.cell(colspan: 2, []), fs-code-cell(colspan: 3, strong[КОДИ]),
    table.cell(colspan: 2, align: right + bottom, [Дата (рік, місяць, число)]),
    fs-code-cell(h.date.at(0)), fs-code-cell(h.date.at(1)), fs-code-cell(h.date.at(2)),
    // form-text: the block «КОДИ» of the blank (НП(С)БО 1, додаток 1): the enterprise «за ЄДРПОУ» by the form itself
    fs-filled("Підприємство", h.enterprise), [за ЄДРПОУ], fs-code-cell(colspan: 3, h.edrpou),
    ..if h.showCodes {(
      fs-filled("Територія", h.territory), [за КАТОТТГ], fs-code-cell(colspan: 3, text(size: 7pt, h.katottg)),
      fs-filled(h.at("legalFormLabel", default: "Організаційно-правова форма господарювання"), h.legalForm, label-width: 44mm), [#h.at("legalFormCodeLabel", default: "за КОПФГ")], fs-code-cell(colspan: 3, h.kopfg),
      fs-filled("Вид економічної діяльності", h.activity), [за КВЕД], fs-code-cell(colspan: 3, h.kved),
    )} else { () },
    // наказ № 483 (з 01.01.2027): «… за КВЕД ________ за NACE 2.1-UA»
    ..if h.showCodes and h.at("showNace", default: false) {(
      table.cell([]), [за NACE 2.1-UA], fs-code-cell(colspan: 3, h.at("nace", default: "")),
    )} else { () },
    ..if h.showCodes and h.employees != "" {(
      table.cell(colspan: 5, fs-filled("Середня кількість працівників", h.employees, width: 30mm)),
    )} else { () },
    ..if h.showCodes {(
      table.cell(colspan: 5, fs-filled(h.addressLabel, h.address)),
    )} else { () },
    table.cell(colspan: 5, [Одиниця виміру: #h.unit]),
    ..if h.standards {(
      table.cell(colspan: 2, [Складено (зробити позначку «v» у відповідній клітинці): за положеннями (стандартами) бухгалтерського обліку]),
      fs-code-cell(colspan: 3, [v]),
      table.cell(colspan: 2, [за міжнародними стандартами фінансової звітності]),
      fs-code-cell(colspan: 3, []),
    )} else { () },
  )
}

/// The title of a form: the set («Фінансова звітність малого підприємства»), the title, the
/// period and, on the right, «Форма № 1-м | Код за ДКУД | 1801006».
#let fs-title(set-title, title, period, form-code, dkud) = {
  align(center, block(above: 8pt, below: 2pt, {
    if set-title != "" {
      text(weight: "bold", size: 10pt, set-title)
      linebreak()
      v(2pt)
    }
    text(weight: "bold", size: 12pt, title)
    linebreak()
    text(size: 10pt, period)
  }))
  align(right, block(below: 4pt, table(
    columns: (auto, auto, 24mm),
    stroke: none,
    inset: (x: 3pt, y: 2.6pt),
    align: horizon,
    [Форма № #form-code], [Код за ДКУД], fs-code-cell(dkud),
  )))
}

/// Signatures: «Керівник ____ (підпис) ____ (Власне ім'я ПРІЗВИЩЕ)».
#let fs-signatures(items) = block(above: 14pt, breakable: false, grid(
  columns: (60mm, 30mm, 6mm, 1fr),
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
