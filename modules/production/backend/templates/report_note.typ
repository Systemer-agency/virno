// report_note — the printed reports of production with signatures: «Калькуляція фактичної
// собівартості продукції» (production_cost_sheet) and «Бухгалтерська довідка-розрахунок
// розподілу загальновиробничих витрат» (overhead_allocation_sheet).
// Data: mod_production::forms::{CostCalculation, OverheadNote}. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, date: d.date, subtitle: d.subtitle)

#data-table(d.lines)

#keep({
  note(d.note)
  signatures(d.signatures, columns: 2)
})
