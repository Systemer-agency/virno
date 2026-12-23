// Shared blocks of the payroll print forms: `#import "/payroll.typ": *`.
// Data: mod_payroll::forms (Rust prepares every value as a formatted string).
//
// The official HR forms (П-1, П-3, П-4, П-5) follow the standard forms approved by the order of
// Держкомстат України of 05.12.2008 № 489: the organization with its ЄДРПОУ code on top, the
// form reference in the right corner, the box «Номер документа / Дата складання», values
// written on lines with captions under them.
#import "/lib.typ": *

/// A value written on a line with its caption under it (`caption-line` of /lib.typ), in the
/// middle of the line.
#let on-line(value, caption, align-to: center) = caption-line(value, caption: caption, align-to: align-to)

/// A label followed by a value on a line: `Прийняти на роботу з ______`.
#let labeled(label, value, caption: none, label-width: auto) = grid(
  columns: (label-width, 1fr),
  column-gutter: 2mm,
  align: (left + top, left + top),
  pad(top: 1pt, label),
  on-line(value, caption, align-to: left),
)

/// The text with its first letter in upper case (a caption of the party at the start of a cell).
#let capitalized(s) = {
  let c = s.clusters()
  if c.len() == 0 { s } else { upper(c.first()) + c.slice(1).join() }
}

/// Top of an official form: the organization (name on a line, the code of the party in a box
/// under its caption, `codeCaption` of the block of the organization) on the left, the form
/// reference on the right.
#let official-head(org, form-lines) = grid(
  columns: (1fr, 58mm),
  column-gutter: 10mm,
  {
    v(2mm)
    on-line(val(org, "name"), "найменування підприємства (установи, організації)")
    v(1mm)
    grid(
      columns: (auto, 30mm),
      column-gutter: 2mm,
      align: horizon,
      text(size: small-size + 1pt, capitalized(val(org, "codeCaption"))),
      box(width: 100%, stroke: rule-stroke, inset: (x: 3pt, y: 3pt), align(center, text(weight: "bold", val(org, "code")))),
    )
  },
  if form-lines.len() > 0 { align(left, text(size: small-size + 0.5pt, form-lines.join("\n"))) },
)

/// The box «Номер документа / Дата складання» of the official forms.
#let number-box(number, date) = table(
  columns: (32mm, 32mm),
  inset: (x: 3pt, y: 3pt),
  align: center + horizon,
  fill: (x, y) => if y == 0 { header-fill } else { none },
  text(size: small-size + 0.5pt)[Номер документа],
  text(size: small-size + 0.5pt)[Дата складання],
  text(weight: "bold", number),
  date,
)

/// The title of an HR order: the number box, «НАКАЗ (РОЗПОРЯДЖЕННЯ)» and the subject.
#let order-title(subject, number, date) = align(center, block(above: 4mm, below: 5mm, {
  number-box(number, date)
  v(3mm)
  text(size: 12pt, weight: "bold")[НАКАЗ (РОЗПОРЯДЖЕННЯ)]
  linebreak()
  text(size: 11pt, weight: "bold", subject)
}))

/// The employee block of an order: name and personnel number, department, position.
#let employee-lines(p, department: "") = {
  grid(
    columns: (1fr, 30mm),
    column-gutter: 6mm,
    on-line(text(weight: "bold", val(p, "name")), "прізвище, ім'я, по батькові"),
    on-line(val(p, "tabNumber"), "табельний номер"),
  )
  on-line(department, "назва структурного підрозділу")
  let code = if present(val(p, "positionCode")) { ", код за КП " + val(p, "positionCode") } else { "" }
  on-line(val(p, "position") + code, "назва професії (посади), код за Класифікатором професій")
}

/// Signatures of an order: the head of the organization and the employee's acknowledgement.
#let order-signs(head) = keep({
  v(6mm)
  grid(
    columns: (52mm, 1fr, 26mm, 1fr),
    column-gutter: 4mm,
    align: (left + top, center + bottom, center + bottom, center + bottom),
    text(weight: "bold")[Керівник підприємства\ (установи, організації)],
    on-line(val(head, "position"), "посада"),
    on-line("", "підпис"),
    on-line(val(head, "name"), "власне ім'я, прізвище"),
  )
  v(4mm)
  grid(
    columns: (52mm, 40mm, 1fr),
    column-gutter: 4mm,
    align: (left + top, center, left + top),
    text(weight: "bold")[З наказом (розпорядженням)\ ознайомлений(а)],
    on-line("", "підпис працівника"),
    pad(top: 1pt)[«\_\_\_\_» \_\_\_\_\_\_\_\_\_\_\_\_\_\_ 20\_\_\_ р.],
  )
})

/// Signatures of the persons who prepared and checked a calculation.
#let calc-signs(items) = signatures(items, columns: 2)

/// A section title of the accounting part of a form («Розрахунок …»).
#let calc-title(t) = block(above: 4mm, below: 3mm, width: 100%, {
  line(length: 100%, stroke: (paint: luma(120), thickness: 0.5pt, dash: "dashed"))
  v(2mm)
  align(center, text(weight: "bold", size: base-size + 1pt, t))
})

/// Label–value pairs of a calculation, values right aligned and bold:
///   #calc-lines((("Середньоденна заробітна плата", "1 000,00"), …))
#let calc-lines(items) = {
  let rows = items.filter(i => present(i.at(1)))
  if rows.len() > 0 {
    block(above: 4pt, below: 6pt, grid(
      columns: (1fr, auto),
      column-gutter: 6mm,
      row-gutter: 4pt,
      align: (left, right),
      ..rows.map(i => (i.at(0), box(text(weight: "bold", i.at(1))))).flatten(),
    ))
  }
}

/// Signatures one per line: the role, then the position, the signature and the name on lines
/// with captions (wide forms where the three-column `signatures` block is too narrow).
#let sign-lines(items, role-width: 38mm) = block(above: 8pt, breakable: false, {
  for s in items {
    grid(
      columns: (role-width, 60mm, 30mm, 60mm),
      column-gutter: 4mm,
      align: (left + top, center + bottom, center + bottom, center + bottom),
      pad(top: 1pt, text(weight: "bold", val(s, "role"))),
      on-line(val(s, "position"), "посада"),
      on-line("", "підпис"),
      on-line(val(s, "name"), "власне ім'я, прізвище"),
    )
    v(2pt)
  }
})

/// The title of an HR form without a standard form (orders of ДСТУ 4163:2020, schedules,
/// notices): the number box, the kind of the document, the subject and a subtitle (the mark
/// «(перевірити)» of a layout not yet checked against an official blank).
#let hr-title(kind, subject, number, date, subtitle: "") = align(center, block(above: 4mm, below: 5mm, {
  if present(number) or present(date) {
    number-box(number, date)
    v(3mm)
  }
  text(size: 12pt, weight: "bold", kind)
  if present(subject) {
    linebreak()
    text(size: 11pt, weight: "bold", subject)
  }
  if present(subtitle) {
    linebreak()
    text(size: small-size + 0.5pt, fill: caption-fill, subtitle)
  }
}))

/// Signatures of the head of the organization only (orders without the acknowledgement of one
/// employee).
#let head-sign(head) = keep({
  v(6mm)
  grid(
    columns: (52mm, 1fr, 26mm, 1fr),
    column-gutter: 4mm,
    align: (left + top, center + bottom, center + bottom, center + bottom),
    text(weight: "bold")[Керівник підприємства\ (установи, організації)],
    on-line(val(head, "position"), "посада"),
    on-line("", "підпис"),
    on-line(val(head, "name"), "власне ім'я, прізвище"),
  )
})

/// The acknowledgement of an employee: «З … ознайомлений(а)», a line for the signature and
/// the date.
#let ack-line(label) = keep({
  v(4mm)
  grid(
    columns: (52mm, 40mm, 1fr),
    column-gutter: 4mm,
    align: (left + top, center, left + top),
    text(weight: "bold", label),
    on-line("", "підпис працівника"),
    pad(top: 1pt)[«\_\_\_\_» \_\_\_\_\_\_\_\_\_\_\_\_\_\_ 20\_\_\_ р.],
  )
})
