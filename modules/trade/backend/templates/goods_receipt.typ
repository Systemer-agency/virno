// goods_receipt — «Прибуткова накладна» (purchase_receipt).
// Data: mod_trade::forms::GoodsReceipt. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.receiver)
#doc-title(d.title, number: d.number, date: d.date)

#parties(("Постачальник", d.supplier), ("Одержувач", d.receiver))
#info(
  ("Договір", d.contract),
  ("Документ постачальника", d.incoming),
  ("Склад", d.warehouse),
  ("Оплатити до", d.dueDate),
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
