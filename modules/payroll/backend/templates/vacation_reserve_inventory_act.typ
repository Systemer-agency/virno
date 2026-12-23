// vacation_reserve_inventory_act — «Акт інвентаризації забезпечення виплат відпусток» of the
// document month_closing of December (Положення № 879 розд. III п. 8.2, 8.6).
// Data: mod_payroll::payroll::closing::print::reserve_inventory_act. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#act-header(d.org, d.approve)
#doc-title(d.title, number: d.number, date: d.date, subtitle: d.subtitle)
#info(..d.info.map(i => (i.at(0), i.at(1))))

#section("1. Розрахунок забезпечення за працівниками")
#data-table(d.table)

#section("2. Порівняння з даними бухгалтерського обліку")
#totals(
  ("Забезпечення за результатами інвентаризації", d.need),
  ("За даними бухгалтерського обліку (сальдо 471 до коригування)", d.balance),
  (d.correctionLabel, d.correction),
)
#amount-words(d.needWords, label: "Забезпечення за інвентаризацією (словами)")
#if present(d.posted) {
  block(above: 8pt, below: 3pt, sticky: true, text(weight: "bold", "Проводки коригування на дату інвентаризації"))
  data-table(d.posted)
}
#note(d.protocol)

#keep({
  section("Інвентаризаційна комісія")
  signatures(d.commission, columns: 3)
  signatures(d.checked, columns: 2)
})
