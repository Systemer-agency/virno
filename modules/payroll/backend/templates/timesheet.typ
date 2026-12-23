// timesheet — «Табель обліку використання робочого часу», типова форма № П-5 (наказ
// Держкомстату України від 05.12.2008 № 489), landscape. As on the blank, each employee takes
// two lines for each half of the month: the codes of the days (days 1–15 and «Х», then 16–31)
// and the hours under them. A day off is an empty cell (the form has no code for it).
// Totals: days and hours worked, of them the hours ВЧ (03), РН (04), НУ (05), РВ (06), and the
// absences by code in days.
// Data: mod_payroll::forms::TimesheetForm. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#official-head(d.org, d.formRef)
#v(2mm)
#grid(
  columns: (1fr, auto),
  column-gutter: 8mm,
  align: (left + bottom, right + bottom),
  {
    text(size: 12pt, weight: "bold")[ТАБЕЛЬ]
    linebreak()
    text(size: 11pt, weight: "bold")[обліку використання робочого часу за #d.period]
    v(1mm)
    on-line(d.division, "назва структурного підрозділу")
  },
  table(
    columns: (30mm, 26mm, 24mm, 24mm),
    inset: (x: 3pt, y: 3pt),
    align: center + horizon,
    fill: (x, y) => if y < 2 { header-fill } else { none },
    table.cell(rowspan: 2, text(size: small-size + 0.5pt)[Номер документа]),
    table.cell(rowspan: 2, text(size: small-size + 0.5pt)[Дата складання]),
    table.cell(colspan: 2, text(size: small-size + 0.5pt)[Звітний період]),
    text(size: small-size + 0.5pt)[з],
    text(size: small-size + 0.5pt)[по],
    text(weight: "bold", d.number), d.date, d.from, d.to,
  ),
)
#v(1mm)
#text(size: 8pt, d.norm)
#v(1mm)

#let hd(t) = text(size: 6.5pt, weight: "bold", t)
#let code-cell(c) = {
  let code = c.at(0)
  if code == "Х" { text(size: 6pt, fill: caption-fill, "Х") } else { text(size: 6.5pt, weight: "bold", code) }
}
#let hours-cell(c) = text(size: 6pt, c.at(1))
#let half-cell(h) = if h.days != "0" or h.hours != "0" { text(size: 6.5pt)[#h.days дн.\ #h.hours год.] } else { "" }
#let sm(t) = text(size: 6.5pt, t)

#{
  set par(leading: 0.25em)
  set text(size: 7pt)
  table(
    columns: (6mm, 10mm, 1fr) + (7mm,) * 16 + (13mm, 9mm, 10mm, 8mm, 8mm, 8mm, 8mm, 30mm),
    inset: (x: 1.2pt, y: 1.8pt),
    align: (x, y) => if y >= 4 and (x == 2 or x == 26) { left + horizon } else { center + horizon },
    fill: (x, y) => if y < 4 { header-fill } else { none },
    table.header(
      repeat: true,
      table.cell(rowspan: 3, hd[№ з/п]),
      table.cell(rowspan: 3, hd[Табель-\ ний номер]),
      table.cell(rowspan: 3, hd[Прізвище, ім'я, по батькові, посада]),
      table.cell(colspan: 16, hd[Відмітки про явки та неявки за числами місяця (код / годин)]),
      table.cell(rowspan: 3, hd[Разом за половину місяця]),
      table.cell(colspan: 6, hd[Відпрацьовано за місяць]),
      table.cell(rowspan: 3, hd[Неявки за причинами (код – днів), примітка]),
      ..range(1, 17).map(i => table.cell(rowspan: 2, text(size: 6pt, weight: "bold")[#if i < 16 { str(i) } else { "Х" }\ #str(i + 15)])),
      table.cell(rowspan: 2, hd[днів]),
      table.cell(rowspan: 2, hd[годин]),
      table.cell(colspan: 4, hd[з них годин]),
      hd[ВЧ], hd[РН], hd[НУ], hd[РВ],
      ..range(1, 28).map(i => text(size: 5.5pt, str(i))),
    ),
    ..d.rows.map(r => (
      // days 1–15: the codes, then the hours
      table.cell(rowspan: 4, r.n),
      table.cell(rowspan: 4, r.tabNumber),
      table.cell(rowspan: 4, [#strong(r.name)#if present(r.position) [\ #text(size: 6pt, fill: caption-fill, r.position)]]),
      ..r.first.map(code-cell),
      table.cell(rowspan: 2, half-cell(r.half1)),
      table.cell(rowspan: 4, strong(r.days)),
      table.cell(rowspan: 4, strong(r.hours)),
      table.cell(rowspan: 4, sm(r.evening)),
      table.cell(rowspan: 4, sm(r.night)),
      table.cell(rowspan: 4, sm(r.overtime)),
      table.cell(rowspan: 4, sm(r.weekend)),
      table.cell(rowspan: 4, text(size: 6.5pt)[#r.absent#if present(r.note) [\ #text(fill: caption-fill, r.note)]]),
      ..r.first.map(hours-cell),
      // days 16–31: the codes, then the hours
      ..r.second.map(code-cell),
      table.cell(rowspan: 2, half-cell(r.half2)),
      ..r.second.map(hours-cell),
    )).flatten(),
    table.cell(colspan: 20, align: right + horizon, strong[Разом]),
    strong(d.totalDays), strong(d.totalHours),
    sm(d.totalEvening), sm(d.totalNight), sm(d.totalOvertime), sm(d.totalWeekend),
    text(size: 6.5pt, d.totalAbsent),
  )
}

#keep({
  v(2mm)
  if d.legend.len() > 0 {
    text(size: 7pt)[*Умовні позначення:* #d.legend.join("; "). Вихідні та святкові (неробочі) дні — порожні клітинки.]
  }
  v(2mm)
  signatures(d.signatures, columns: 3)
  v(1mm)
  text(size: 7pt)[Дата: #d.signDate]
})
