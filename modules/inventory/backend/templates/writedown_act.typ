// writedown_act — «Акт уцінки запасів до чистої вартості реалізації» (inventory_writedown).
// Data: mod_inventory::forms::WritedownAct. Blocks: /lib.typ, /inventory.typ.
#import "/inventory.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#inv-head(d.org, approval: d.approval)
#doc-title(d.title, number: d.number, date: d.date)

#info(
  ("Склад", d.warehouse),
  ("Матеріально відповідальна особа", d.responsible),
  ("Підстава", d.basis),
)

#statement(d.opening)

#data-table(d.lines)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  [Усього найменувань: #d.count]
  amount-words(d.words, label: "Сума уцінки", vat: "без ПДВ")
  if present(d.restorationWords) {
    amount-words(d.restorationWords, label: "Сума відновлення", vat: "без ПДВ")
  }
  if d.entries.len() > 0 {
    summary-lines("Кореспонденція рахунків", d.entries.map(e => (e.at(0), e.at(1))))
  }
  if present(d.conclusion) { info(("Висновок комісії", d.conclusion)) }
  signatures(d.signatures, columns: 2)
})
