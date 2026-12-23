// salary_change_order — «Наказ про зміну посадових окладів», document
// `salary_change`. No standard form: requisites of ст. 9 Закону № 996-XIV, ДСТУ 4163:2020; the
// subtitle carries «(перевірити)». A table of the employees: salary before and after, the date,
// a column for the acknowledgement.
// Data: mod_payroll::forms::personnel::SalaryChangeOrder. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#official-head(d.org, ())
#hr-title("НАКАЗ", "про зміну посадових окладів", d.number, d.date, subtitle: d.subtitle)

#par[*Встановити* з #d.from посадові оклади (тарифні ставки) працівникам згідно з переліком (#d.count осіб):]
#v(2mm)
#data-table(d.rows)
#if present(d.indexation) { note(d.indexation) }
#if present(d.comment) { par(d.comment) }
#labeled([Підстава], d.basis, caption: "рішення власника, колективний договір, положення про оплату праці тощо")

#head-sign(d.head)
#v(4mm)
#signatures(d.signatures, columns: 2)
