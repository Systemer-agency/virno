// services_act — «Акт надання послуг (виконаних робіт)» / Certificate of Completion
// (sales_invoice), in Ukrainian, English or both.
// Data: mod_trade::documents::sales_invoice::print::services_act. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#doc-titles(d.titles, subtitle: d.subtitle)

#parties(..d.parties.map(p => (p.at(0), p.at(1))))
#info((d.contractLabel, d.contract))

#texts(d.preamble)

#data-table(d.lines)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  [#d.countLabel: #d.count]
  amount-words(d.words, label: d.wordsLabel, vat: d.vatWords)
  texts(d.statement, below: 6pt)
  if present(d.comment) { info((d.commentLabel, d.comment)) }
  signatures(d.signatures, columns: 2)
  note(d.footnote)
})
