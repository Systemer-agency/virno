// party_change_act — акти заміни сторони зобов'язання: «Акт переведення боргу»,
// «Акт про відступлення права вимоги», «Акт передачі розрахунків правонаступнику»
// (trade.debt_transfer, trade.claim_assignment, trade.succession).
// Data: mod_trade::documents::party_change::print. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#doc-title(d.title, number: d.number, date: d.date, subtitle: d.subtitle)

#parties(..d.parties.map(p => (p.at(0), p.at(1))))

#if present(d.basis) { info(("Підстава", d.basis)) }

#block(below: 6pt, par(justify: true, d.preamble))
#block(below: 8pt, {
  set par(justify: true)
  enum(..d.points)
})

#data-table(d.lines)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  amount-words(d.words, label: d.wordsLabel)
  if present(d.comment) { info(("Коментар", d.comment)) }
  signatures(d.signatures, columns: d.columns)
})
