// transfer_order — «Наказ про переведення (переміщення)», document `hr_transfer`.
// No standard form: requisites of ст. 9 Закону № 996-XIV, ДСТУ 4163:2020; the subtitle carries
// «(перевірити)» until the layout is checked. Terms «було / стало», the dates, the consent of the
// employee (ст. 32 КЗпП), the basis; the head, the acknowledgement, the executor, the HR officer.
// Data: mod_payroll::forms::personnel::TransferOrder. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#official-head(d.org, ())
#hr-title("НАКАЗ", "про переведення (переміщення)", d.number, d.date, subtitle: d.subtitle)

#labeled([*#d.verb*], d.kind, caption: "вид переведення")
#grid(
  columns: (1fr, 30mm),
  column-gutter: 6mm,
  on-line(text(weight: "bold", val(d.employee, "name")), "прізвище, ім'я, по батькові"),
  on-line(val(d.employee, "tabNumber"), "табельний номер"),
)
#labeled([з], d.from)
#if d.temp {
  labeled([по], d.to, caption: "тимчасове переведення (ст. 33, 34 КЗпП)")
}
#v(2mm)
#data-table(d.terms)
#if present(d.returnText) { note(d.returnText) }
#if present(d.partTime) { labeled([Умови роботи], d.partTime) }
#if present(d.indexation) { note(d.indexation) }
#if present(d.consent) { labeled([Згода працівника], d.consent) }
#labeled([Підстава], d.basis, caption: "заява працівника, службова записка, подання керівника підрозділу тощо")

#order-signs(d.head)
#v(4mm)
#signatures(d.signatures, columns: 2)
