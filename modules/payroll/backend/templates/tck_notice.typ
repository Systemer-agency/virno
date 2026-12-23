// tck_notice_print — «Повідомлення про зміну облікових даних» за бланком додатка 4 Порядку
// № 1487 (у ред. постанови КМУ від 10.12.2025 № 1644), document `tck_notice`, portrait: one
// sheet per person — the addressee (ТЦК та СП / орган СБУ / підрозділ розвідувального органу)
// and the 11 points of the blank; signed by the head only.
// Data: mod_payroll::forms::personnel::f5::TckNoticePrint. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#for (i, x) in d.sheets.enumerate() {
  if i > 0 { pagebreak() }
  align(right, text(size: small-size, fill: caption-fill, d.subtitle))
  v(2mm)
  grid(
    columns: (1fr, 90mm),
    column-gutter: 8mm,
    {
      text(weight: "bold", val(d.org, "name"))
      linebreak()
      text(size: small-size, val(d.org, "codeLabel") + " " + val(d.org, "code"))
      if present(d.orgAddress) { linebreak(); text(size: small-size, d.orgAddress) }
    },
    {
      on-line(text(weight: "bold", d.tck), "найменування районного (міського) територіального центру комплектування та соціальної підтримки, органу СБУ, відповідного підрозділу розвідувального органу")
    },
  )
  hr-title("ПОВІДОМЛЕННЯ", "про зміну облікових даних", d.number, d.date)
  for it in x.items {
    labeled(it.at(0), it.at(1), label-width: 70mm)
    v(1mm)
  }
  v(2mm)
  note(d.deadline)
  if present(d.sent) { labeled([Подання], d.sent + if present(d.registryRef) { ", " + d.registryRef } else { "" }) }
  head-sign(d.head)
}
#if d.sheets.len() == 0 { note("У повідомленні немає рядків.") }
