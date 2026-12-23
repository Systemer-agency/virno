// offset_act — «Акт взаємозаліку» зустрічних однорідних вимог (debt_offset).
// Data: mod_trade::forms::OffsetAct. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#doc-title(d.title, number: d.number, date: d.date, subtitle: d.subtitle)

#parties(("Сторона 1", d.org), ("Сторона 2", d.counterparty))

#block(below: 6pt, par(justify: true, d.preamble))
#block(below: 8pt, {
  set par(justify: true)
  enum(..d.points)
})

#data-table(d.lines)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  amount-words(d.words, label: "Сума зарахування")
  if present(d.comment) { info(("Коментар", d.comment)) }
  signatures(d.signatures, columns: 2)
})
