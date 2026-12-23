// dismissal_amounts_notice — «Повідомлення про нараховані суми, належні працівникові при
// звільненні» (ст. 116 КЗпП: the written notice of the sums accrued before they are paid; ст. 47:
// the settlement on the day of dismissal), document `dismissal`. A free form, marked
// «(перевірити)»: every kind of payment with its period and amount, the withholdings, the
// amount to pay; the head, the chief accountant, the executor; the receipt of the employee.
// Data: mod_payroll::forms::personnel::DismissalAmountsNotice. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#official-head(d.org, ())
#hr-title("ПОВІДОМЛЕННЯ", "про нараховані суми, належні працівникові при звільненні", d.number, d.date, subtitle: d.subtitle)

#grid(
  columns: (1fr, 30mm),
  column-gutter: 6mm,
  on-line(text(weight: "bold", d.employee.name), "прізвище, ім'я, по батькові працівника"),
  on-line(d.employee.tabNumber, "табельний номер"),
)
#on-line(d.employee.position, "посада (професія)")
#v(3mm)
#par(justify: true, d.intro)
#v(1mm)
#data-table(d.table)
#if d.formulas.len() > 0 { note("Розрахунок: " + d.formulas.join("; ") + ".") }
#keep({
  text(weight: "bold")[Утримано:]
  calc-lines(d.withheld)
  calc-lines(d.toPay)
})
#if present(d.payrollNote) { note(d.payrollNote) }
#par(justify: true, d.payDay)

#head-sign(d.head)
#v(4mm)
#signatures(d.signatures, columns: 2)
#ack-line([Повідомлення отримав(ла)])
