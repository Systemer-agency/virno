// tax_invoice — «Податкова накладна» (document tax_invoice), landscape: the blank of the form
// approved by наказ Міністерства фінансів України від 31.12.2015 № 1307 у редакції наказу № 400
// від 09.08.2024 (зі змінами наказу № 418 від 28.08.2024), чинна з 01.10.2024; звірено з
// z0137-16 і PDF архіву j1201016.arj 12.11.2026. Every cell is a tag of J1201016 (`d.v.TAG`);
// data: mod_vat::invoices::documents::tax_invoice::print::tax_invoice (LAYOUT).
#import "/lib.typ": *
#import "/vat.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)
// the quotes and apostrophes as the blank has them (and as the data strings have them)
#set smartquote(enabled: false)

#grid(
  columns: (140mm, 1fr),
  column-gutter: 6mm,
  head-table(d, (
    ("Зведена податкова накладна", tv(d, "R01G1")),
    ("Складена на операції, звільнені від оподаткування", tv(d, "R03G10S")),
  )),
  grif(d.grif),
)

#block(above: 3pt, below: 1pt, grid(
  columns: (1fr, auto, 8mm, auto, 4mm, auto),
  align: (center + horizon, center + top, center, center + top, center + horizon, center + top),
  text(size: 12pt, weight: "bold", "Податкова накладна"),
  boxed(tv(d, "HFILL"), 8, "(дата складання)"),
  [],
  boxed(tv(d, "HNUM"), 7, "(порядковий номер)"),
  text(weight: "bold", "/"),
  box(align(center, {
    boxes(tv(d, "HNUM1"), 1)
    super[1]
  })),
))

#parties-block(
  d,
  ("HNAMESEL", "HKSEL", "HNUM2", "HTINSEL", "HKS"),
  ("HNAMEBUY", "HKBUY", "HFBUY", "HTINBUY", "HKB"),
)

#section-a(d.sectionA)

#section-b(
  widths: (7mm, 1fr, 16mm, 9mm, 15mm, 20mm, 14mm, 9mm, 14mm, 34mm, 9mm, 11mm, 28mm, 18mm),
  head: (
    table.cell(colspan: 14, align: left, text(weight: "bold", "Розділ Б")),
    hc([№ \ з/п], rowspan: 3),
    hc("Опис (номенклатура) товарів/послуг продавця", rowspan: 3),
    hc("Код", colspan: 4),
    hc("Одиниця виміру товару/послуги", colspan: 2),
    hc("Кількість (об'єм, обсяг)", rowspan: 3),
    hc("Ціна постачання одиниці товару/послуги або максимальна роздрібна ціна товарів без урахування податку на додану вартість", rowspan: 3),
    hc("Код ставки", rowspan: 3),
    hc([Код пільги#super[8]], rowspan: 3),
    hc("Обсяги постачання (база оподаткування) без урахування податку на додану вартість", rowspan: 3),
    hc("Сума податку на додану вартість", rowspan: 3),
    hc("товару згідно з УКТ ЗЕД", rowspan: 2),
    hc("ознака товару", colspan: 2),
    hc("послуги згідно з Державним класифікатором продукції та послуг", rowspan: 2),
    hc("умовне позначення (українське)", rowspan: 2),
    hc("код", rowspan: 2),
    hc([імпорт#super[6]]),
    hc([власна сільськогосподарська продукція#super[7]]),
  ),
  numbers: d.numbers,
  aligns: (center, left, center, center, center, center, center, center, right, right, center, center, right, right),
  rows: d.rows,
)

#keep({
  set text(size: vat-size)
  v(2pt)
  align(center)[Суми податку на додану вартість, нараховані (сплачені) у зв'язку з постачанням товарів / послуг, зазначених у цій накладній, визначені правильно, відповідають сумі податкових зобов'язань продавця.]
  signer(d)
})

#footnotes[
  #footnotes-common("товарів, до яких застосовано режим експортного забезпечення (далі - окремих видів товарів)")

  #super[6] У разі постачання товару, ввезеного на митну територію України, у графі 3.2.1 проставляється позначка "Х".

  #super[7] У разі постачання на митній території України або вивезення за межі митної території України у митному режимі експорту окремих видів товарів, які є власною сільськогосподарською продукцією у розумінні підпункту 14.1.33#super[1] пункту 14.1 статті 14 Податкового кодексу України, у графі 3.2.2 проставляється позначка «Х».

  #footnote-8(d, "9")
]

#reference(d.reference)
