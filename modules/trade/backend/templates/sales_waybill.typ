// sales_waybill — «Видаткова накладна» / Delivery Note (sales_invoice), in Ukrainian, English or
// both.
// Data: mod_trade::documents::sales_invoice::print::sales_waybill. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#doc-titles(d.titles)

#parties(..d.parties.map(p => (p.at(0), p.at(1))))
#info(..d.info.map(i => (i.at(0), i.at(1))))

#data-table(d.lines)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  [#d.countLabel: #d.count]
  amount-words(d.words, label: d.wordsLabel, vat: d.vatWords)
  if present(d.comment) { info((d.commentLabel, d.comment)) }
  signatures(d.signatures, columns: 2)
  note(d.footnote)
})
