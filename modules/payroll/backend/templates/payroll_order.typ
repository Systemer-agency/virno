// payroll_order — orders and calculations of the payroll documents without a standard state
// form: «Розрахунок допомоги у зв'язку з вагітністю та пологами», «Наказ про оплату за
// середнім заробітком», «Наказ про роботу понад норму», «Наказ про призупинення трудового
// договору», «Наказ про встановлення базового місяця індексації», «Розпорядження про
// утримання із заробітної плати». Requisites of a primary document (ст. 9 Закону № 996-XIV):
// the title, number and date, the organization, the content of the operation and its measures,
// positions and names of the responsible persons with places for signatures.
// Data: mod_payroll::forms::orders. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#if d.isOrder {
  order-title(d.subject, d.number, d.date)
} else {
  doc-title(d.title, number: d.number, date: d.date, subtitle: d.subtitle)
}

#if d.employee != none {
  employee-lines(d.employee, department: d.department)
  v(2mm)
}
#for l in d.lines {
  labeled(l.at(0), l.at(1), caption: l.at(2, default: none))
}
#for s in d.sections {
  if present(val(s, "title")) { section(s.title) }
  if val(s, "table", default: none) != none { data-table(s.table) }
  if present(val(s, "lines", default: ())) { calc-lines(s.lines) }
  if present(val(s, "note")) { note(s.note) }
}
#if present(d.words) { amount-words(d.words, label: d.wordsLabel) }
#if d.head != none { order-signs(d.head) }
#if present(d.signatures) {
  keep({
    v(4mm)
    calc-signs(d.signatures)
  })
}
