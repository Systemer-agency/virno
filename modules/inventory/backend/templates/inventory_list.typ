// inventory_list — «Інвентаризаційний опис» товарно-матеріальних цінностей (inventory_count).
// Data: mod_inventory::forms::InventoryList. Content after «Положення про інвентаризацію активів
// та зобов'язань» (наказ Мінфіну від 02.09.2014 № 879), columns after типова форма № інв-3.
// Blocks: /lib.typ, /inventory.typ.
#import "/inventory.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#inv-head(d.org)
#doc-title(d.title, number: d.number, date: d.date, subtitle: d.subtitle)

#info(
  ("Склад (місце зберігання)", d.warehouse),
  ("Матеріально відповідальна особа", d.responsible),
  ("Підстава", d.order),
  ("Дата інвентаризації", d.asOf),
)

#section("Розписка")
#keep({
  statement(d.receiptBefore)
  signatures(d.responsibleSignature, columns: 2)
})

#v(4pt)
#grouped-table(d.lines, d.groups)

#keep({
  summary-lines("Разом за описом:", d.summary.map(s => (s.at(0), s.at(1))))
  if present(d.comment) { info(("Примітка", d.comment)) }
  signatures(d.commission, columns: 2)
})

#keep({
  v(6pt)
  statement(d.receiptAfter)
  signatures(d.responsibleSignature, columns: 2)
  v(6pt)
  statement(d.checkedText)
  signatures(d.checked, columns: 2)
})
