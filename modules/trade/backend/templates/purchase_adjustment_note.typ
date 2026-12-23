// purchase_adjustment_note — «Довідка про коригування вартості надходження» (purchase_adjustment):
// the internal primary document of the change of the price of a receipt (ст. 9 Закону № 996-XIV);
// the supplier's document (an additional agreement, an act) is its basis.
// Data: mod_trade::documents::purchase_adjustment::print::adjustment_note. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#doc-title(d.title, number: d.number, date: d.date, subtitle: d.subtitle)

#parties(("Покупець", d.org), ("Постачальник", d.counterparty))
#info(..d.info.map(r => (r.at(0), r.at(1))))

#data-table(d.lines)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  amount-words(d.words, label: "Сума зміни з ПДВ")
  if present(d.comment) { info(("Коментар", d.comment)) }
  signatures(d.signatures, columns: 2)
})
