// vat_adjustment — «Розрахунок коригування кількісних і вартісних показників до податкової
// накладної» (document tax_adjustment), landscape: the blank of додаток 2 до податкової
// накладної, наказ Міністерства фінансів України від 31.12.2015 № 1307 у редакції наказу № 400
// від 09.08.2024 (зі змінами наказу № 418 від 28.08.2024), чинна з 01.10.2024; звірено з
// z0137-16 і PDF J1201216 архіву j1201016.arj 12.11.2026. Every cell is a tag of J1201216
// (`d.v.TAG`); data: mod_vat::invoices::documents::tax_adjustment::print::vat_adjustment
// (LAYOUT).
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
    ("Підлягає реєстрації в ЄРПН постачальником (продавцем)", tv(d, "HERPN0")),
    ("Підлягає реєстрації в ЄРПН отримувачем (покупцем)", tv(d, "HERPN")),
    ("До зведеної податкової накладної", tv(d, "R01G1")),
    ("До податкової накладної, складеної на операції, звільнені від оподаткування", tv(d, "R03G10S")),
  )),
  grif(d.grif),
)

// the number and the reference to the tax invoice
#let number-line(date, num, code, branch: none, mark: none) = {
  let cols = (auto, 6mm, auto, 4mm, auto)
  let cells = (
    boxed(date, 8, "(дата складання)"),
    text(weight: "bold", "№"),
    boxed(num, 7, "(порядковий номер)"),
    text(weight: "bold", "/"),
    box(align(center, {
      boxes(code, 1)
      if mark != none { super(mark) }
    })),
  )
  if branch != none {
    cols += (4mm, auto)
    cells += (text(weight: "bold", "/"), boxes(branch, 4))
  }
  grid(columns: cols, column-gutter: 1pt, align: center + top, ..cells)
}

#block(above: 3pt, below: 1pt, grid(
  columns: (1fr, 8mm, auto),
  column-gutter: 2pt,
  row-gutter: 2pt,
  align: (center + horizon, right + top, left + top),
  text(size: 11pt, weight: "bold", "Розрахунок коригування кількісних і вартісних показників"),
  [],
  number-line(tv(d, "HFILL"), tv(d, "HNUM"), tv(d, "HNUM1"), mark: "1"),
  text(size: 11pt, weight: "bold", "до податкової накладної"),
  text(weight: "bold", "від"),
  number-line(tv(d, "HPODFILL"), tv(d, "HPODNUM"), tv(d, "HPODNUM1"), branch: tv(d, "HPODNUM2")),
))

#parties-block(
  d,
  ("HNAMESEL", "HKSEL", "HNUM2", "HTINSEL", "HKS"),
  ("HNAMEBUY", "HKBUY", "HFBUY", "HTINBUY", "HKB"),
)

#section-a(d.sectionA)

#section-b(
  widths: (6mm, 14mm, 9mm, 11mm, 1fr, 15mm, 8mm, 12mm, 17mm, 12mm, 8mm, 13mm, 20mm, 17mm, 15mm, 8mm, 10mm, 22mm, 17mm),
  head: (
    table.cell(colspan: 19, align: left, text(weight: "bold", "Розділ Б")),
    hc([№ \ з/п], rowspan: 3),
    hc("№ з/п рядка податкової накладної, що коригується або додається", rowspan: 3),
    hc("Причина коригування", colspan: 2),
    hc("Опис (номенклатура) товарів/послуг, вартість чи кількість яких коригується", rowspan: 3),
    hc("Код", colspan: 4),
    hc("Одиниця виміру товару/послуги", colspan: 2),
    hc("Коригування кількості", colspan: 2),
    hc("Коригування вартості", colspan: 2),
    hc("Код ставки", rowspan: 3),
    hc([Код пільги#super[8]], rowspan: 3),
    hc("Обсяги постачання (база оподаткування) без урахування податку на додану вартість", rowspan: 3),
    hc("Сума податку на додану вартість", rowspan: 3),
    hc("код причини", rowspan: 2),
    hc("№ з/п групи коригування", rowspan: 2),
    hc("товару згідно з УКТ ЗЕД", rowspan: 2),
    hc("ознака товару", colspan: 2),
    hc("послуги згідно з Державним класифікатором продукції та послуг", rowspan: 2),
    hc("умовне позначення (українське)", rowspan: 2),
    hc("код", rowspan: 2),
    hc("кількість, об'єм, обсяг (-) (+)", rowspan: 2),
    hc("ціна постачання товарів / послуг або максимальна роздрібна ціна товарів", rowspan: 2),
    hc("ціна або максимальна роздрібна ціна (-) (+)", rowspan: 2),
    hc("кількість постачання товарів / послуг", rowspan: 2),
    hc([імпорт#super[6]]),
    hc([власна сільськогосподарська продукція#super[7]]),
  ),
  numbers: d.numbers,
  aligns: (center, center, center, center, left, center, center, center, center, center, center, right, right, right, right, center, center, right, right),
  rows: d.rows,
)

// the registered tax invoice / adjustment of reason type 20 (footnote 9)
#let registered(caption, p, reg-caption) = grid(
  columns: (95mm, auto, 5mm, auto, 4mm, auto, 4mm, auto, 5mm, auto),
  align: (left + top, center + top, center + horizon, center + top, center + horizon, center + top, center + horizon, center + top, center + horizon, center + top),
  caption,
  boxed(tv(d, p + "G1D"), 8, "(дата складання)"),
  text(weight: "bold", "№"),
  boxed(tv(d, p + "G2"), 7, "(порядковий номер)"),
  text(weight: "bold", "/"),
  boxes(tv(d, p + "G3"), 1),
  text(weight: "bold", "/"),
  boxes(tv(d, p + "G4"), 4),
  text(weight: "bold", "№"),
  boxed(tv(d, p + "G5"), 10, reg-caption),
)

#keep({
  set text(size: vat-size)
  v(2pt)
  align(center)[Суми податку на додану вартість, які скориговані у зв'язку зі зміною кількісних чи вартісних показників, що зазначені в цьому розрахунку, визначені правильно та включені до податкового зобов'язання.]
  v(3pt)
  registered(
    [Інформаційні дані щодо складеної та зареєстрованої в Єдиному реєстрі податкових накладних податкової накладної#super[9]],
    "R0301",
    "(реєстраційний номер податкової накладної)",
  )
  v(2pt)
  registered(
    [Інформаційні дані щодо складеного та зареєстрованого в Єдиному реєстрі податкових накладних розрахунку коригування до податкової накладної, складеної повторно на операцію, за якою в Єдиному реєстрі податкових накладних вже зареєстрована податкова накладна#super[8]],
    "R0302",
    "(реєстраційний номер розрахунку коригування)",
  )
  signer(d)
})

#footnotes[
  #footnotes-common("окремих видів товарів")

  #super[6] У разі постачання товару, ввезеного на митну територію України, у графі 4.2.1 проставляється позначка "Х".

  #super[7] У разі постачання на митній території України або вивезення за межі митної території України у митному режимі експорту окремих видів товарів, які є власною сільськогосподарською продукцією у розумінні підпункту 14.1.33#super[1] пункту 14.1 статті 14 Податкового кодексу України, у графі 3.2.2 проставляється позначка «Х».

  #footnote-8(d, "12")

  #super[9] Заповнюється у разі зазначення у верхній лівій частині розрахунку коригування типу причини 20.
]

#reference(d.reference)
