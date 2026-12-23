// Shared blocks of the blanks of the tax invoice and of додаток 2 «Розрахунок коригування»
// (наказ Мінфіну від 31.12.2015 № 1307 у редакції наказу № 400 від 09.08.2024, чинна з
// 01.10.2024): `#import "/vat.typ": *`. Every value comes from mod_vat::invoices::print::blank
// (Rust), already formatted, by the tag of the XSD (`d.v.HFILL`).
#import "/lib.typ": *

#let vat-size = 6pt
#let caption-size = 5pt
#let box-w = 3.6mm
#let box-h = 3.8mm

/// A small caption under a value of the blank.
#let cap(t) = text(size: caption-size, t)

/// The value of a tag, "" when absent.
#let tv(d, tag) = d.v.at(tag, default: "")

/// Width of a digit of Liberation Sans in the boxes (0.556 em of 8 pt).
#let digit-w = 4.448pt

/// The boxes of the blank: one character in each of `n` boxes of width `w` (more when the
/// value is longer). The value is one run of text spaced to the boxes, so that it is read (and
/// copied) as one number: `10032026`, not `1 0 0 3 …`.
#let boxes(s, n, w: box-w) = {
  let s = if s == none { "" } else { s }
  let count = calc.max(n, s.clusters().len())
  box(width: count * w, height: box-h, {
    place(grid(columns: (w,) * count, rows: box-h, stroke: rule-stroke, ..range(count).map(_ => [])))
    place(left + horizon, dx: (w - digit-w) / 2, text(size: 8pt, weight: "bold", tracking: w - digit-w, s))
  })
}

/// A value in a framed field with a caption under it.
#let framed(value, caption, width: 100%) = block(width: width, below: 3pt, {
  block(
    width: 100%,
    height: box-h,
    inset: (x: 3pt),
    stroke: rule-stroke,
    align(left + horizon, text(weight: "bold", if value == none or value == "" { [] } else { value })),
  )
  align(center, cap(caption))
})

/// Boxes with a caption under them.
#let boxed(s, n, caption) = box(align(center, {
  boxes(s, n)
  linebreak()
  cap(caption)
}))

/// One mark row of the top left table: label and a box.
#let mark-row(label, value, bold: true) = (
  table.cell(colspan: 4, text(weight: if bold { "bold" } else { "regular" }, label)),
  table.cell(colspan: 2, align(center + horizon, text(weight: "bold", value))),
)

/// The top left table of the blank: `marks` — (label, value) rows, then the reason type
/// (`HORIG1`, `HTYPR` in two boxes) and the export information (contract `R001G…`, customs
/// declaration `R002G…`).
#let head-table(d, marks) = {
  set text(size: vat-size)
  let b(tag) = text(weight: "bold", tv(d, tag))
  table(
    columns: (16mm, 18mm, 1fr, 38mm, 5mm, 5mm),
    inset: (x: 2.5pt, y: 1.3pt),
    stroke: rule-stroke,
    align: left + horizon,
    ..marks.map(m => mark-row(m.at(0), m.at(1))).flatten(),
    table.cell(colspan: 4, rowspan: 2)[*Не підлягає наданню отримувачу (покупцю)* з причини \ (зазначається відповідний тип причини)],
    table.cell(colspan: 2, align(center, b("HORIG1"))),
    table.cell(colspan: 2, inset: 0pt, boxes(tv(d, "HTYPR"), 2, w: 5mm)),
    table.cell(colspan: 6)[*Інформація про операцію з вивезення товарів за межі митної території України:*],
    table.cell(rowspan: 2, align(center)[договір \ (контракт)]),
    align(center, b("R001G1D")),
    align(center, b("R001G2S")),
    table.cell(colspan: 3, align(center, b("R001G3"))),
    align(center, cap("(дата)")),
    align(center, cap("(номер)")),
    table.cell(colspan: 3, align(center, cap("(відмітка про форвардний контракт)"))),
    table.cell(rowspan: 2, align(center)[митна \ декларація]),
    align(center, b("R002G1D")),
    table.cell(colspan: 4, align(center, b("R002G2S"))),
    align(center, cap("(дата)")),
    table.cell(colspan: 4, align(center, cap("(номер)"))),
  )
}

/// The grif in the top right corner.
#let grif(lines) = align(right, block(width: 80mm, align(left, text(size: small-size + 1pt, lines.join("\n")))))

/// One party: «Постачальник (продавець)» / «Отримувач (покупець)» with the tags of its cells:
/// `t` = (name, ІПН, branch, tax number, code).
#let party(d, label, t) = block(width: 100%, inset: (x: 4pt, y: 3pt), stroke: rule-stroke, {
  set text(size: vat-size)
  set par(leading: 0.3em, spacing: 0.3em)
  text(weight: "bold", size: base-size - 1pt, label)
  v(1pt)
  framed(tv(d, t.at(0)), "(найменування; прізвище (за наявності), ім'я, по батькові (за наявності) — для фізичної особи — підприємця)")
  grid(
    columns: (auto, auto, 1fr, auto),
    column-gutter: 2.5mm,
    align: center + top,
    boxed(tv(d, t.at(1)), 12, "(індивідуальний податковий номер)"),
    boxed(tv(d, t.at(2)), 4, [(номер філії#super[2])]),
    boxed(tv(d, t.at(3)), 10, [(податковий номер платника податку#super[3] або серія (за наявності) та номер паспорта#super[4])]),
    boxed(tv(d, t.at(4)), 1, [(код#super[5])]),
  )
})

/// The two parties side by side.
#let parties-block(d, seller, buyer) = block(above: 3pt, below: 4pt, grid(
  columns: (1fr, 1fr),
  column-gutter: 4mm,
  party(d, "Постачальник (продавець)", seller),
  party(d, "Отримувач (покупець)", buyer),
))

/// «Розділ А»: rows `(no, label, value)` from the layout.
#let section-a(rows, title: "Розділ А") = {
  set text(size: vat-size)
  table(
    columns: (9mm, 1fr, 34mm),
    inset: (x: 3pt, y: 1.2pt),
    stroke: rule-stroke,
    align: (x, y) => (center, left, right).at(x) + horizon,
    table.cell(colspan: 3, align: left, text(weight: "bold", title)),
    ..rows.map(r => (text(weight: "bold", r.no), text(weight: "bold", r.label), box(text(weight: "bold", r.value)))).flatten(),
  )
}

/// A header cell of «Розділ Б».
#let hc(t, colspan: 1, rowspan: 1) = table.cell(
  colspan: colspan,
  rowspan: rowspan,
  fill: header-fill,
  align: center + horizon,
  text(hyphenate: true, weight: "bold", t),
)

/// «Розділ Б»: `head` — header cells (`hc`), `numbers` — the graph numbers row
/// ("1", "2", "3.1", …), `aligns` per column, `rows` — arrays of strings. The header repeats
/// on every page; right and centered cells never wrap.
#let section-b(widths: (), head: (), numbers: (), aligns: (), rows: (), size: vat-size) = {
  set text(size: size)
  set par(leading: 0.3em, justify: false)
  table(
    columns: widths,
    inset: (x: 1.5pt, y: 1.6pt),
    stroke: rule-stroke,
    align: (x, y) => aligns.at(x, default: left) + top,
    table.header(
      repeat: true,
      ..head,
      ..numbers.map(n => table.cell(fill: header-fill, align: center, text(size: caption-size, weight: "bold", n))),
    ),
    ..rows
      .map(r => range(widths.len()).map(i => {
        let c = r.at(i, default: "")
        if aligns.at(i, default: left) == left { c } else { box(c) }
      }))
      .flatten(),
  )
}

/// The signatory of the blank: «Посадова (уповноважена) особа / фізична особа (законний
/// представник)», `HBOS` and `HKBOS`.
#let signer(d) = block(above: 3pt, breakable: false, width: 100%, {
  set text(size: vat-size)
  grid(
    columns: (62mm, 1fr, 8mm, auto),
    align: (left + top, center + top, left, center + top),
    [Посадова (уповноважена) особа / фізична особа \ (законний представник)],
    {
      block(width: 100%, inset: (bottom: 1.5pt), stroke: (bottom: 0.4pt + black), text(weight: "bold", size: base-size - 1pt, if tv(d, "HBOS") == "" { [#h(1pt)] } else { tv(d, "HBOS") }))
      cap("(Власне ім'я ПРІЗВИЩЕ (за наявності))")
    },
    [],
    {
      boxes(tv(d, "HKBOS"), 10)
      linebreak()
      cap([(реєстраційний номер облікової картки платника податків \ або серія (за наявності) та номер паспорта#super[4])])
    },
  )
})

/// The footnotes common to the tax invoice and to додаток 2 (1–5, as the blank states them).
#let footnotes-common(code7) = [
  #super[1] У порядковому номері після символу "/" зазначається код 5 - у разі складання податкової накладної оператором інвестору за багатосторонньою угодою про розподіл продукції; код 6 - у разі складання податкової накладної для операцій з постачання товарів, базою оподаткування для яких встановлено максимальні роздрібні ціни або код 7 - у разі складання податкової накладної за операцією з вивезення за межі митної території України у митному режимі експорту #code7 платниками податку на додану вартість, які відповідають вимогам, визначеним підпунктом "а" підпункту 97.2 пункту 97 підрозділу 2 розділу XX "Перехідні положення" Податкового кодексу України.

  #super[2] Зазначається у разі постачання / придбання товарів/послуг філією (структурним підрозділом), яка (який) фактично є від імені головного підприємства — платника податку стороною договору.

  #super[3] Зазначається податковий номер платника податку відповідно до Порядку обліку платників податків і зборів, затвердженого наказом Міністерства фінансів України від 09 грудня 2011 року № 1588, зареєстрованого в Міністерстві юстиції України 29 грудня 2011 року за № 1562/20300 (у редакції наказу Міністерства фінансів України від 22 квітня 2014 року № 462).

  #super[4] Серію (за наявності) та номер паспорта зазначають громадяни України, до паспортів яких внесена відмітка, що свідчить про наявність права здійснювати будь-які платежі за серією (за наявністю) та номером паспорта.

  #super[5] #tax-number-sources
]

/// Footnote 8 of the blank: the line `R003G10S` and its caption (`graph` — the graph of the
/// benefit code: 9 of the tax invoice, 12 of додаток 2).
#let footnote-8(d, graph) = {
  grid(
    columns: (auto, 1fr),
    column-gutter: 1pt,
    super[8],
    block(width: 100%, inset: (bottom: 1.5pt), stroke: (bottom: 0.4pt + black), align(center, text(weight: "bold", tv(d, "R003G10S")))),
  )
  align(center)[(у разі відсутності пільги у довідниках податкових пільг у графі #graph проставляється умовний код "99999999", а у цій графі зазначаються відповідні пункти (підпункти), статті, підрозділи, розділи Податкового кодексу України та/або міжнародного договору, якими передбачено звільнення від оподаткування).]
}

/// The footnotes block under the blank.
#let footnotes(body) = block(above: 4pt, width: 100%, {
  set text(size: caption-size)
  set par(spacing: 0.3em, leading: 0.25em, justify: true)
  line(length: 30mm, stroke: 0.4pt)
  body
})

/// Reference lines under the blank: not requisites of the blank, separated from it.
#let reference(items) = {
  let rows = items.filter(i => present(i.at(1)))
  if rows.len() > 0 {
    block(above: 5pt, breakable: false, width: 100%, inset: (top: 3pt), stroke: (top: (paint: caption-fill, thickness: 0.5pt, dash: "dashed")), {
      set text(size: small-size)
      set par(leading: 0.3em)
      text(weight: "bold", "Довідково (не є реквізитами бланка):")
      v(0pt)
      grid(
        columns: (auto, 1fr, auto, 1fr),
        column-gutter: 3mm,
        row-gutter: 2pt,
        ..rows.map(i => (i.at(0) + ":", i.at(1))).flatten(),
      )
    })
  }
}
