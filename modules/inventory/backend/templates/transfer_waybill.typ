// transfer_waybill — «Накладна на внутрішнє переміщення» (stock_transfer).
// Data: mod_inventory::forms::TransferWaybill. Columns after типова форма № М-11 (наказ Мінстату
// України від 21.06.1996 № 193). Blocks: /lib.typ, /inventory.typ.
#import "/inventory.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#inv-head(d.org)
#doc-title(d.title, number: d.number, date: d.date)

#info(
  ("Відправник", d.from),
  ("Отримувач", d.to),
  ("Кореспонденція рахунків", d.accounts),
)

#data-table(d.lines)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  [Усього найменувань: #d.count, загальна кількість: #d.totalQty]
  amount-words(d.words, label: "Усього відпущено на суму", vat: "без ПДВ (переміщення за собівартістю)")
  if present(d.comment) { info(("Примітка", d.comment)) }
  signatures(d.signatures, columns: 2)
})
