// regrading_act — «Акт заліку пересортиці» (regrading_offset).
// Data: mod_inventory::documents::regrading_offset::print::regrading_act. Blocks: /lib.typ, /inventory.typ.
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
  info(("Кореспонденція рахунків", d.accounts), ("Примітка", d.comment))
  signatures(d.signatures, columns: 2)
})
