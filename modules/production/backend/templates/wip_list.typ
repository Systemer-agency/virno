// wip_list — «Інвентаризаційний опис незавершеного виробництва» (wip_count).
// Data: mod_production::forms::WipInventoryList. Blocks: /lib.typ.
// Положення про інвентаризацію (наказ Мінфіну від 02.09.2014 № 879): розд. II п. 1 (підстава),
// п. 6 абз. 2 і п. 18 (розписки МВО), розд. III п. 4.6 (опис НЗВ).
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date)
#info(..d.info.map(i => (i.at(0), i.at(1))))

#section("Розписка")
#keep({
  block(above: 6pt, below: 6pt, d.receiptBefore)
  signatures(d.responsibleSignature, columns: 2)
})

#v(4pt)
#data-table(d.lines)

#keep({
  [#d.summary]
  if present(d.results) { block(above: 6pt, d.results) }
  note(d.note)
  signatures(d.signatures, columns: 2)
})

#keep({
  v(6pt)
  block(above: 6pt, below: 6pt, d.receiptAfter)
  signatures(d.responsibleSignature, columns: 2)
})
