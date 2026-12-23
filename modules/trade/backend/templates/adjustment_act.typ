// adjustment_act — «Акт коригування вартості поставки» (sales_adjustment).
// Data: mod_trade::forms::AdjustmentAct. Blocks: /lib.typ.
// Requisites: ст. 9 Закону № 996-XIV, п. 2.3 Положення № 88; basis of the РК (п. 192.1 ПКУ).
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#doc-title(d.title, number: d.number, date: d.date, subtitle: d.subtitle)

#parties(("Постачальник", d.supplier), ("Покупець", d.buyer))
#info(
  ("Договір", d.contract),
  ("Документ поставки", d.sale),
  ("Підстава зміни ціни", d.basis),
)

#data-table(d.lines)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  [Усього найменувань: #d.count]
  amount-words(d.words, label: "Сума зменшення", vat: d.vatWords)
  block(below: 6pt, par(justify: true, d.statement))
  if present(d.comment) { info(("Коментар", d.comment)) }
  signatures(d.signatures, columns: 2)
  note(d.footnote)
})
