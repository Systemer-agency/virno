// payslip — «Розрахунковий листок» (ст. 110 КЗпП України, ст. 30 Закону України «Про оплату
// праці»): one block per employee, several on a page, separated by cut lines.
// Data: mod_payroll::forms::PayslipForm. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#let money(v) = box(v)
// the name of a row with its calculation in one line under it (from the stored explanation;
// shortened by the program, wraps within the column)
#let with-formula(name, f) = if present(f) {
  [#name#linebreak()#text(size: 6pt, fill: caption-fill, f)]
} else { name }
// rows: the cells of the columns, then the calculation of the row (optional)
#let small-table(header, rows, widths, total: none) = {
  let n = widths.len()
  set text(size: 7.5pt)
  set par(leading: 0.3em)
  table(
    columns: widths,
    inset: (x: 2.5pt, y: 2pt),
    stroke: (x, y) => (bottom: 0.4pt + luma(150)),
    align: (x, y) => if x == 0 { left } else { right },
    table.header(..header.map(h => text(weight: "bold", size: 7pt, h))),
    ..rows.map(r => range(n).map(i => if i == 0 { with-formula(r.at(0), r.at(n, default: "")) } else { money(r.at(i)) })).flatten(),
    ..if total != none { total.enumerate().map(((i, c)) => strong(if i == 0 { c } else { money(c) })) } else { () },
  )
}

#let slip(s) = block(breakable: false, width: 100%, inset: (x: 4mm, y: 3.5mm), stroke: 0.6pt, {
  let e = s.employee
  grid(
    columns: (1fr, auto),
    column-gutter: 6mm,
    {
      text(size: 7.5pt, val(d.org, "name"))
      if present(val(d.org, "code")) { text(size: 7.5pt)[, #val(d.org, "codeLabel") #val(d.org, "code")] }
      linebreak()
      text(size: 11pt, weight: "bold", upper(d.title))
      h(2mm)
      text(size: 10pt, weight: "bold", d.period)
    },
    align(right, text(size: 7.5pt)[Табельний № *#val(e, "tabNumber")*\ РНОКПП #val(e, "rnokpp")]),
  )
  v(1mm)
  grid(
    columns: (1fr, auto),
    column-gutter: 6mm,
    [*#e.name*#if present(val(e, "position")) [, #e.position]],
    if val(s, "hourly") == true [Тарифна ставка: *#e.salary грн/год*] else [Оклад: *#e.salary грн*, ставка #e.rate],
  )
  v(1.5mm)
  grid(
    columns: (1.25fr, 1fr),
    column-gutter: 5mm,
    small-table(
      ("Нараховано", "Дні", "Сума, грн"),
      s.accrued,
      (1fr, 9mm, 19mm),
      total: ("Усього нараховано", "", s.accruedTotal),
    ),
    {
      small-table(("Утримано", "Сума, грн"), s.withheld, (1fr, 19mm), total: ("Усього утримано", s.withheldTotal))
      v(1.5mm)
      small-table(("Виплачено", "Сума, грн"), s.paid, (1fr, 19mm), total: ("Усього виплачено", s.paidTotal))
    },
  )
  v(1.5mm)
  grid(
    columns: (auto, 1fr),
    column-gutter: 5mm,
    text(size: 8pt)[Заборгованість на початок місяця: *#money(s.opening) грн*],
    align(right, text(size: 9pt)[*Заборгованість на кінець місяця (до виплати): #money(s.closing) грн*]),
  )
  v(1mm)
  text(size: 6.5pt, fill: caption-fill, s.info.map(i => i.at(0) + ": " + i.at(1) + " грн" + if present(i.at(2, default: "")) { " (" + i.at(2) + ")" } else { "" }).join("; ") + ".")
})

#for (i, s) in d.slips.enumerate() {
  if i > 0 {
    block(above: 3mm, below: 3mm, breakable: false, line(length: 100%, stroke: (paint: luma(110), thickness: 0.5pt, dash: "dashed")))
  }
  slip(s)
}
#if d.slips.len() == 0 {
  note("За місяць немає нарахувань.")
}
