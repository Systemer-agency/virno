// count_comparison — «Порівняльна відомість результатів інвентаризації» (inventory_count),
// landscape. Data: mod_inventory::forms::CountComparison. Content after «Положення про
// інвентаризацію активів та зобов'язань» (наказ Мінфіну від 02.09.2014 № 879), columns after
// типова форма № інв-19. Blocks: /lib.typ, /inventory.typ.
#import "/inventory.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#inv-head(d.org)
#doc-title(d.title, number: d.number, date: d.date, subtitle: d.subtitle)

#info(
  ("Склад (місце зберігання)", d.warehouse),
  ("Матеріально відповідальна особа", d.responsible),
  ("Інвентаризаційний опис", d.list),
  ("Дата інвентаризації", d.asOf),
)

#if d.hasLines {
  grouped-table(d.lines, d.groups)
} else {
  statement(text(weight: "bold", d.noDifferences))
}
#note(d.uncounted)

#keep({
  summary-lines("Результати інвентаризації:", d.summary.map(s => (s.at(0), s.at(1))))
  signatures(d.signatures, columns: 3)
})
