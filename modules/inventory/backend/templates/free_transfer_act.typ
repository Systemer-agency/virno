// free_transfer_act — «Акт приймання-передачі запасів» (free_transfer).
// Data: mod_inventory::documents::free_transfer::print::free_transfer_act. Blocks: /lib.typ, /inventory.typ.
#import "/inventory.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#inv-head(d.org, approval: d.approval)
#doc-title(d.title, number: d.number, date: d.date)

#info(
  ("Склад", d.warehouse),
  ("Матеріально відповідальна особа", d.responsible),
  ("Отримувач", d.recipient),
  ("Вид отримувача", d.kind),
  ("Призначення", d.purpose),
  ("Підстава", d.basis),
)

#statement(d.opening)

#data-table(d.lines)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  [Усього найменувань: #d.count]
  amount-words(d.words, label: "Усього передано на суму", vat: "без ПДВ (за собівартістю)")
  info(("Кореспонденція рахунків", d.accounts), ("ПДВ", d.vat))
  if present(d.comment) { info(("Примітка", d.comment)) }
  signatures(d.signatures, columns: 2)
})
