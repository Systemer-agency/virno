// free_receipt_act — «Акт приймання безоплатно отриманих запасів» (free_receipt).
// Data: mod_inventory::forms::FreeReceiptAct. Blocks: /lib.typ, /inventory.typ.
#import "/inventory.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#inv-head(d.org, approval: d.approval)
#doc-title(d.title, number: d.number, date: d.date)

#info(
  ("Склад", d.warehouse),
  ("Матеріально відповідальна особа", d.responsible),
  ("Дарувальник", d.donor),
  ("Підстава", d.basis),
)

#statement(d.opening)

#data-table(d.lines)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  [Усього найменувань: #d.count]
  amount-words(d.words, label: "Усього отримано на суму")
  info(("Кореспонденція рахунків", d.accounts), ("Примітка", d.comment))
  signatures(d.signatures, columns: 2)
})
