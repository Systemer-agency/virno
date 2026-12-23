// vacation_order — «Наказ (розпорядження) про надання відпустки», типова форма № П-3
// (наказ Держкомстату України від 05.12.2008 № 489), with the calculation of the vacation pay
// by the Order 100 average (постанова КМУ від 08.02.1995 № 100). Document `vacation`.
// Data: mod_payroll::forms::VacationOrder. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#official-head(d.org, d.formRef)
#order-title("про надання відпустки", d.number, d.date)

#employee-lines(d.employee)
// no extra gap before «Надати» (the lines keep their own 5 pt): with a calculation of 12 months,
// a cause of excluded days and the note on the unrounded average the order still fits one page
// (scenario `payroll/explain/print-vacation-100`)
#labeled([*Надати*], d.kind, caption: "вид відпустки")
// the working years the document wrote the days off from (not recomputed for the print); the
// annual vacations only (ст. 6 ч. 1, ст. 10; ст. 19 — the calendar year): the study, creative,
// Chornobyl and unpaid leaves are not granted for a working year
#if d.forWorkYear {
  labeled([за період роботи], d.workYear, caption: d.workYearCaption)
  if d.workYears.len() > 0 {
    block(above: 0pt, below: 5pt, {
      [у тому числі:]
      for l in d.workYears { linebreak(); h(4mm); l }
    })
  }
}
#grid(
  columns: (auto, 22mm, auto, 1fr, auto, 1fr),
  column-gutter: 2mm,
  pad(top: 1pt)[на],
  on-line(text(weight: "bold", d.days), ""),
  pad(top: 1pt)[календарних днів з],
  on-line(d.from, ""),
  pad(top: 1pt)[по],
  on-line(d.to, ""),
)
#labeled([Підстава], d.basis, caption: "заява працівника, графік відпусток тощо")

#order-signs(d.head)

#if d.calc != none {
  let c = d.calc
  calc-title("Розрахунок заробітної плати за час відпустки")
  if present(c.recomputed) { note(c.recomputed) }
  if present(c.basePeriod) {
    info(("Розрахунковий період", c.basePeriod))
  }
  if c.months != none { data-table(c.months) }
  if present(c.text) { note(c.text) }
  calc-lines(c.lines)
  section("Нарахування оплати відпустки за місяцями")
  data-table(c.accruals)
  keep({
    calc-lines(c.totals)
    if present(c.norms) { note(c.norms) }
    calc-signs(c.signatures)
  })
}
