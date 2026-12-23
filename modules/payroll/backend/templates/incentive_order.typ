// incentive_order_print — «Наказ про заохочення», document `incentive_order`.
// No standard form: requisites of ст. 9 Закону № 996-XIV, ДСТУ 4163:2020; «(перевірити)». The
// employees with the kind of the incentive, the reason and the bonus; the agreement with the
// trade union (ст. 144 КЗпП); the note on the labour book (ч. 3 ст. 48 КЗпП).
// Data: mod_payroll::forms::personnel::f5::IncentiveOrderPrint. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#official-head(d.org, ())
#hr-title("НАКАЗ", "про заохочення працівників", d.number, d.date, subtitle: d.subtitle)

#par[*Заохотити* за сумлінну працю та успіхи в роботі (ст. 143 КЗпП):]
#v(2mm)
#data-table(d.rows)
#if present(d.pay) { note(d.pay) }
#note(d.book)
#if present(d.union) { labeled([Погоджено з профспілкою], d.union, caption: "ст. 144 КЗпП") }
#labeled([Підстава], d.basis, caption: "подання керівника підрозділу, положення про преміювання тощо")

#head-sign(d.head)
#ack-line([З наказом ознайомлені])
#v(4mm)
#signatures(d.signatures, columns: 2)
