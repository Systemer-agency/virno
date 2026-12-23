// material_requisition — «Накладна-вимога на відпуск (внутрішнє переміщення) матеріалів»
// (material_issue). Data: mod_production::forms::MaterialRequisition. Blocks: /lib.typ.
// Structure of the former М-11 (наказ Мінстату № 193, lost force on 22.10.2021): a free form
// with the requisites of Art. 9 of Law 996-XIV.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date)
#info(..d.info.map(i => (i.at(0), i.at(1))))

#data-table(d.lines)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  [Усього найменувань: #d.count]
  amount-words(d.words, label: "Усього відпущено на суму", vat: "без ПДВ (за собівартістю)")
  if present(d.note) { note(d.note) }
  signatures(d.signatures, columns: 2)
})
