// offset_notice — «Заява про зарахування зустрічних однорідних вимог» (debt_offset, ЦК ст. 601
// ч. 2): the notice of one party. Data: mod_trade::documents::debt_offset::print::offset_notice.
// Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#parties(("Від", d.org), ("Кому", d.counterparty))

#doc-title(d.title, number: d.number, date: d.date)

#block(below: 6pt, par(justify: true, d.preamble))
#data-table(d.lines)
#block(below: 8pt, {
  set par(justify: true)
  enum(..d.points)
})

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  amount-words(d.words, label: "Сума зарахування")
  if present(d.sending) { info(("Спосіб надіслання", d.sending)) }
  if present(d.comment) { info(("Коментар", d.comment)) }
  signatures(d.signatures, columns: 1)
})
