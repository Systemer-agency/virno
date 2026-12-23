// staff_schedule_print — «Штатний розпис» / «Зміни до штатного розпису»,
// document `staff_schedule`. The model form (додаток 4 до наказу Мін'юсту № 1860/5, checked
// 05.11.2026) is not mandatory; all its columns are here, the allowances are extra. The head approves the
// table; positions by division with subtotals and the total; the changes — only the positions
// that differ from the table in force before, «було / стало».
// Data: mod_payroll::forms::personnel::StaffSchedulePrint. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#act-header(d.org, d.approve)
#hr-title(d.title, "", d.number, d.date, subtitle: d.subtitle)
#align(center)[вводиться в дію з #d.effective]
#if present(d.previous) { align(center, text(size: small-size + 1pt, d.previous)) }
#v(3mm)
#data-table(d.table)
#keep({
  calc-lines(d.summary)
  if present(d.basis) { labeled([Підстава], d.basis) }
  signatures(d.signatures, columns: 3)
})
