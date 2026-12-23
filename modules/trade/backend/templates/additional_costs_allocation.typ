// additional_costs_allocation — «Довідка-розрахунок розподілу додаткових витрат на придбання»
// (additional_costs): the internal primary document of the distribution of the costs of a purchase
// (delivery, insurance, a refined customs payment) between the goods of the receipts
// (ст. 9 Закону № 996-XIV; НП(С)БО 9 п. 9); the supplier's document (an act, an invoice, a
// declaration) is its basis.
// Data: mod_trade::documents::additional_costs::print::allocation_note. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#doc-title(d.title, number: d.number, date: d.date, subtitle: d.subtitle)

#parties(("Покупець", d.org), ("Постачальник", d.counterparty))
#info(..d.info.map(r => (r.at(0), r.at(1))))

#data-table(d.lines)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  amount-words(d.words, label: "Сума витрат з ПДВ")
  if present(d.comment) { info(("Коментар", d.comment)) }
  signatures(d.signatures, columns: 2)
})
