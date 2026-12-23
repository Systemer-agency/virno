// military_list_print — «Списки персонального військового обліку призовників,
// військовозобов'язаних та резервістів» (додаток 5 Порядку № 1487 у ред. постанови № 916 зі
// змінами № 812), from the report `hr_military_list`, landscape. 18 columns of the appendix; a
// separate list for every group of п. 36 (officers; soldiers, sergeants and petty officers;
// women; conscripts). The head and the person responsible for the military registration sign.
// Data: mod_payroll::forms::personnel::f5::MilitaryListPrint. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#align(center, block(above: 2mm, below: 4mm, {
  text(size: 12pt, weight: "bold", "СПИСКИ")
  linebreak()
  text(size: 11pt, weight: "bold", "персонального військового обліку призовників, військовозобов'язаних та резервістів")
  linebreak()
  text(weight: "bold", val(d.org, "name"))
  linebreak()
  [станом на #d.date]
  linebreak()
  text(size: small-size + 0.5pt, fill: caption-fill, d.subtitle)
}))

#for g in d.groups {
  block(above: 3mm, below: 2mm, text(weight: "bold", g.title))
  data-table(g.rows)
  labeled([Усього осіб у списку], g.count)
}
#if d.groups.len() == 0 { note("На дату немає працівників, які перебувають на військовому обліку.") }
#note(d.note)

#head-sign(d.head)
#v(4mm)
#signatures(d.signatures, columns: 2)
