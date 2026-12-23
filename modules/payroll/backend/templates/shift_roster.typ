// shift_roster_print — «Графік змінності», document `shift_roster`, landscape.
// A free form (ст. 58 КЗпП), marked «(перевірити)»: employee × days, the start of the shift and
// its hours, the totals of the month; the acquaintance of the employees with signatures.
// Data: mod_payroll::forms::personnel::ShiftRosterPrint. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#grid(
  columns: (1fr, 62mm),
  column-gutter: 10mm,
  official-head(d.org, ()),
  approve-block(d.approve),
)
#hr-title("ГРАФІК ЗМІННОСТІ", "на " + d.period, d.number, d.date, subtitle: d.subtitle)
#info(("Структурний підрозділ", d.division), ("Графік роботи", d.schedule))
#v(1mm)

#let hd(t) = text(size: 6pt, weight: "bold", t)
#let n = d.days.len()
#{
  set par(leading: 0.25em)
  set text(size: 6.5pt)
  table(
    columns: (6mm, 1fr) + (5.8mm,) * n + (8mm, 10mm, 9mm, 9mm),
    inset: (x: 1pt, y: 1.8pt),
    align: (x, y) => if y >= 2 and x == 1 { left + horizon } else { center + horizon },
    fill: (x, y) => if y < 2 { header-fill } else if x >= 2 and x < n + 2 and d.weekend.at(x - 2) { luma(245) } else { none },
    table.header(
      repeat: true,
      table.cell(rowspan: 2, hd[№ з/п]),
      table.cell(rowspan: 2, hd[Прізвище, ім'я, по батькові, табельний номер, посада]),
      table.cell(colspan: n, hd[Числа місяця: початок зміни (верхній рядок) і тривалість, год (нижній рядок)]),
      table.cell(colspan: 4, hd[За місяць]),
      ..d.days.map(x => hd(x)),
      hd[змін], hd[годин], hd[нічних], hd[вечір-?ніх],
    ),
    ..d.rows.map(r => (
      table.cell(rowspan: 2, r.n),
      table.cell(rowspan: 2, [#strong(r.name) #text(fill: caption-fill, r.tabNumber)#if present(r.position) [\ #text(size: 6pt, fill: caption-fill, r.position)]]),
      ..r.starts.map(x => text(size: 5.3pt, x)),
      table.cell(rowspan: 2, r.shifts),
      table.cell(rowspan: 2, strong(r.total)),
      table.cell(rowspan: 2, r.night),
      table.cell(rowspan: 2, r.evening),
      ..r.hours.map(x => text(size: 6pt, weight: "bold", x)),
    )).flatten(),
    table.cell(colspan: n + 2, align: right + horizon, strong[Разом]),
    strong(d.totalShifts), strong(d.totalHours), "", "",
  )
}
#note(d.notice)

#keep({
  v(2mm)
  text(weight: "bold")[З графіком змінності ознайомлені:]
  v(1mm)
  line-table(
    widths: (8mm, 1fr, 18mm, 40mm, 30mm),
    header: ("№ з/п", "Прізвище, ім'я, по батькові", "Табельний номер", "Підпис", "Дата ознайомлення"),
    aligns: (center, left, center, center, center),
    rows: d.ack,
  )
})
#signatures(d.signatures, columns: 2)
