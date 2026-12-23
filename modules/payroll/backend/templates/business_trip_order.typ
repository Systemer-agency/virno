// business_trip_order — «Наказ про направлення у відрядження», document
// `business_trip`. No standard form: requisites of ст. 9 Закону № 996-XIV, ДСТУ 4163:2020; the
// subtitle carries «(перевірити)». The travellers (dates, days, advance), the destination, the
// host, the purpose, the financing, the guarantee of ст. 121 КЗпП; the head, the acknowledgement
// in the table, the executor and the HR officer.
// Data: mod_payroll::forms::personnel::f5::BusinessTripOrder. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#official-head(d.org, ())
#hr-title("НАКАЗ", "про направлення у відрядження", d.number, d.date, subtitle: d.subtitle)

#par[*Направити у службове відрядження* (#d.kind):]
#v(2mm)
#data-table(d.rows)
#labeled([Місце призначення], d.destination, caption: "країна, населений пункт")
#if present(d.host) { labeled([Сторона, що приймає], d.host) }
#labeled([Мета відрядження], d.purpose)
#labeled([Джерело фінансування], d.financing)
#note(d.pay)
#labeled([Підстава], d.basis, caption: "службова записка, запрошення, договір тощо")

#head-sign(d.head)
#v(4mm)
#signatures(d.signatures, columns: 2)

// the accounting part: the pay of the days of the trip by the average of each traveller, from the
// stored explanation of the document
#if d.calc.len() > 0 {
  calc-title("Розрахунок оплати днів відрядження за середнім заробітком")
  for c in d.calc {
    section(c.name)
    if c.months != none { data-table(c.months) }
    calc-lines(c.lines)
    if present(c.note) { note(c.note) }
  }
  keep({
    v(4mm)
    calc-signs(d.calcSignatures)
  })
}
