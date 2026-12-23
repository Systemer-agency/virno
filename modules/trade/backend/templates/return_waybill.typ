// return_waybill — «Накладна на повернення» (customer_return, supplier_return).
// Data: mod_trade::forms::ReturnWaybill. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#doc-title(d.title, number: d.number, date: d.date, subtitle: d.subtitle)

#parties(("Постачальник", d.supplier), ("Покупець", d.buyer))
#info(
  ("Договір", d.contract),
  ("Підстава", d.basis),
  ("Причина повернення", d.reason),
  ("Склад", d.warehouse),
)

#data-table(d.lines)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  [Усього найменувань: #d.count]
  amount-words(d.words, vat: d.vatWords)
  if present(d.comment) { info(("Коментар", d.comment)) }
  signatures(d.signatures, columns: 2)
  note(d.footnote)
})
