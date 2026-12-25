// allowance_order_print — «Наказ про доплати й надбавки», document `hr.allowance_order`.
// No standard form: requisites of ст. 9 Закону № 996-XIV, ДСТУ 4163:2020; «(перевірити)». The
// employees with the allowance set or stopped, its size and its term (ст. 97 КЗпП).
// Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#official-head(d.org, ())
#hr-title("НАКАЗ", "про доплати й надбавки", d.number, d.date, subtitle: d.subtitle)

#par[*Наказую* встановити (припинити) працівникам доплати й надбавки (ст. 97 КЗпП):]
#v(2mm)
#data-table(d.rows)
#labeled([Підстава], d.basis, caption: "колективний договір, положення про оплату праці, подання керівника підрозділу")

#head-sign(d.head)
#ack-line([З наказом ознайомлені])
#v(4mm)
#signatures(d.signatures, columns: 2)
