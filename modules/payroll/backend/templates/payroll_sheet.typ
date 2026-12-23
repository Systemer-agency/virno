// payroll_sheet — «Розрахунково-платіжна відомість» (landscape). The grouping of the columns
// (нараховано — утримано — до виплати) follows the standard form № П-7 «Розрахунково-платіжна
// відомість (зведена)», наказ Держкомстату України від 05.12.2008 № 489.
// Data: mod_payroll::forms::PayrollSheet (rows of 19 cells: name and position are merged).
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#grid(
  columns: (1fr, auto),
  column-gutter: 10mm,
  {
    text(weight: "bold", val(d.org, "name"))
    if present(val(d.org, "code")) { [, #val(d.org, "codeCaption") #val(d.org, "code")] }
  },
  if present(d.number) { number-box(d.number, d.date) },
)
#align(center, block(above: 5mm, below: 4mm, {
  text(size: 12pt, weight: "bold", upper(d.title))
  linebreak()
  text(size: 10pt, d.caption)
}))

#let widths = (6mm, 9mm, 1fr, 14mm, 8mm, 15mm, 13mm, 14mm, 14mm, 13mm, 15mm, 14mm, 13mm, 16mm, 14mm, 15mm, 15mm, 14mm)
#let hd(t) = text(size: 6.5pt, weight: "bold", t)
// long words of narrow columns are hyphenated
#let hdh(t) = text(size: 6.5pt, weight: "bold", hyphenate: true, t)
#let num(v) = box(v)
#let body-row(r, bold: false) = {
  let cell(v) = if bold { strong(v) } else { v }
  (
    cell(r.at(0)),
    cell(r.at(1)),
    if bold { [#strong(r.at(2))#if present(r.at(3)) [ (#r.at(3))]] } else {
      [#r.at(2)#if present(r.at(3)) [\ #text(size: 6pt, fill: caption-fill, r.at(3))]]
    },
    ..r.slice(4).map(c => cell(num(c))),
  )
}

#{
  set text(size: 7pt)
  set par(leading: 0.35em)
  table(
    columns: widths,
    inset: (x: 2pt, y: 2.4pt),
    align: (x, y) => if y < 3 { center + horizon } else if x < 2 or x == 4 { center + top } else if x == 2 { left + top } else { right + top },
    fill: (x, y) => if y < 3 { header-fill } else { none },
    table.header(
      repeat: true,
      table.cell(rowspan: 2, hd[№ з/п]),
      table.cell(rowspan: 2, hd[Табель-\ ний номер]),
      table.cell(rowspan: 2, hd[Прізвище, ім'я, по батькові, посада]),
      table.cell(rowspan: 2, hd[Оклад (тарифна ставка)]),
      table.cell(rowspan: 2, hdh[Відпрацьовано днів]),
      table.cell(colspan: 6, hd[Нараховано, грн]),
      table.cell(colspan: 4, hd[Утримано, грн]),
      table.cell(rowspan: 2, hdh[Аванс, оплата відпустки, інші виплати до розрахунку, грн]),
      table.cell(rowspan: 2, hd[До виплати, грн]),
      table.cell(rowspan: 2, hdh[ЄСВ, нарахований роботодавцем, грн]),
      hd[Оплата за окладом],
      hd[Премії],
      hdh[Оплата відпустки, компенсація за невикористану відпустку],
      hdh[Допомога по тимчасовій непрацездатності],
      hdh[Інші нарахування],
      hd[Усього],
      hd[ПДФО],
      hd[Військовий збір],
      [#hd[Інші утримання] #text(size: 5.5pt, hyphenate: true)[(аліменти, профспілкові внески, позики тощо)]],
      hd[Усього],
      ..range(1, 19).map(i => text(size: 5.5pt, str(i))),
    ),
    ..d.rows.map(r => body-row(r)).flatten(),
    ..body-row(d.totals, bold: true),
  )
}

#keep({
  v(3mm)
  [Сума до виплати за відомістю: *#d.toPay грн* (#d.words)]
  if present(d.footnote) { note(d.footnote) }
  sign-lines(d.signatures)
})
